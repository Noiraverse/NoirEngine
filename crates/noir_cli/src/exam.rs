//! `noir exam`: a fixed list of checks that says what the engine can do.
//!
//! Each item runs headless and reports pass or fail, a metric and a reason.
//! An item for a feature the engine lacks fails and names the missing
//! feature, so the scorecard doubles as the to-do list.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use noir_core::replay::{self, Replay};
use noir_core::sample;
use noir_render::{Offscreen, pixel_hash, sample_frame};
use serde_json::json;

use crate::exam_checks as checks;
use crate::exam_plan::PLANNED;
use crate::game::Game;

/// The sample's state hash for seed 42 after 600 frames. It must match on
/// every machine; a change means the simulation changed.
const SAMPLE_GOLDEN: u64 = 0x0a14_2e7d_1d86_79a8;
/// Sprites that must render at 60 fps for `speed.sprites` to pass.
const SPRITE_TARGET: usize = 10_000;
const FRAME_BUDGET: Duration = Duration::from_nanos(1_000_000_000 / 60);

pub const USAGE: &str = "\
Usage: noir exam [--only PREFIX] [--games DIR] [--result FILE] [--list]

Runs every exam item headless, prints a scorecard and writes the result
JSON (default exam-result.json). Run a release build for the speed items:
  cargo run --release -p noir_cli -- exam

  --only PREFIX   Run only items whose id starts with PREFIX, e.g. physics
  --games DIR     Where game projects live (default games)
  --result FILE   Where to write the result JSON
  --list          Print every item and its pass bar without running anything

The full list, with each pass bar and how it's measured, is in docs/exam.md.

Exit codes: 0 every item passed, 1 some item failed, 2 bad usage.";

pub struct Ctx {
    pub games: PathBuf,
}

pub struct Outcome {
    pub pass: bool,
    pub metric: String,
    pub reason: Option<String>,
}

pub fn pass(metric: impl Into<String>) -> Outcome {
    Outcome {
        pass: true,
        metric: metric.into(),
        reason: None,
    }
}

pub fn fail(metric: impl Into<String>, reason: impl Into<String>) -> Outcome {
    Outcome {
        pass: false,
        metric: metric.into(),
        reason: Some(reason.into()),
    }
}

/// Items with a time bar. A burst of load on the machine can push one run
/// past its bar, so a failing one that measured something runs once more,
/// two seconds later, and must pass the same bar then. The metric shows the
/// second run's numbers, then the first's, and the score line counts the
/// items that passed only on the second run.
const TIMED: [&str; 10] = [
    "bench.entities",
    "bench.physics_bodies",
    "bench.text_glyphs",
    "bench.frame_time",
    "bench.startup",
    "bench.open_time",
    "bench.particles",
    "3d.instancing",
    "2d.tilemap",
    "agent.rebuild",
];

/// A failed timed item gets a second run, unless it measured nothing: then
/// it failed for another reason, which a second run wouldn't change (CODE-18).
fn worth_a_second_run(id: &str, out: &Outcome) -> bool {
    !out.pass && TIMED.contains(&id) && !out.metric.is_empty()
}

struct Item {
    id: &'static str,
    title: &'static str,
    planned: Option<&'static str>,
    run: fn(&Ctx, &str) -> Outcome,
}

fn items() -> Vec<Item> {
    let mut v = vec![
        Item {
            id: "core.determinism",
            title: "Same seed, same state hash, on every machine",
            planned: None,
            run: determinism,
        },
        Item {
            id: "core.replay",
            title: "Recorded inputs replay; a changed input is caught at the right frame",
            planned: None,
            run: replay_check,
        },
        Item {
            id: "core.control",
            title: "A driven session equals the same inputs replayed",
            planned: None,
            run: control_check,
        },
        Item {
            id: "core.screenshot",
            title: "Headless screenshots, same pixels for the same state",
            planned: None,
            run: screenshot,
        },
        Item {
            id: "text.render",
            title: "Text draws in the built-in font, pixel for pixel",
            planned: None,
            run: text_render,
        },
        Item {
            id: "speed.sprites",
            title: "Sprite stress (bunnymark-style): sprites at 60 fps",
            planned: None,
            run: sprites,
        },
    ];
    for (id, title) in [
        (
            "physics.box_stack",
            "A stack of 10 boxes settles and stays standing",
        ),
        (
            "physics.pyramid",
            "A 20-row box pyramid settles without collapsing",
        ),
        (
            "physics.ball_pit",
            "500 balls fall into a pit and come to rest",
        ),
        (
            "physics.determinism",
            "Two physics runs give identical state hashes",
        ),
    ] {
        v.push(Item {
            id,
            title,
            planned: None,
            run: physics,
        });
    }
    for (id, title, run) in [
        (
            "core.hot_reload",
            "Scene edits reload live; a broken edit keeps the old scene and says why",
            checks::hot_reload as fn(&Ctx, &str) -> Outcome,
        ),
        (
            "core.errors",
            "Bad scene and replay files get errors that name the line and the fix",
            checks::errors,
        ),
        (
            "core.ecs_fuzz",
            "100,000 random spawn/insert/remove/despawn steps match a simple reference model",
            checks::ecs_fuzz,
        ),
        (
            "bench.entities",
            "100,000 moving entities update in under 2 ms a frame",
            checks::entities,
        ),
        (
            "bench.physics_bodies",
            "2,000 dynamic boxes step in under 4 ms",
            checks::physics_bodies,
        ),
        (
            "bench.memory",
            "Memory stays flat (within 1%) over 10,000 spawn/despawn cycles",
            checks::memory,
        ),
        (
            "bench.draw_calls",
            "10,000 sprites over 8 textures draw in 16 batches or fewer",
            checks::draw_calls,
        ),
        (
            "bench.text_glyphs",
            "20,000 glyphs on screen at 60 fps",
            checks::text_glyphs,
        ),
        (
            "bench.compile_time",
            "A clean release build of a game takes under 2 minutes on this machine",
            checks::compile_time,
        ),
        (
            "bench.frame_time",
            "10,000 sprites for 600 frames: p99 under 16.7 ms, under 1% hitches",
            checks::frame_time,
        ),
        (
            "bench.startup",
            "Headless start to exit in under 500 ms",
            checks::startup,
        ),
        (
            "bench.binary_size",
            "The noir binary is under 30 MB",
            checks::binary_size,
        ),
        (
            "bench.open_time",
            "A game opens its window and shows its first frame in under 1 s",
            checks::open_time,
        ),
        (
            "bench.export",
            "`noir export` packages a finished game in under 60 s, under 30 MB",
            checks::export,
        ),
        (
            "physics.ccd",
            "A ball at 6000 units/s doesn't pass through a thin wall",
            checks::ccd,
        ),
        (
            "input.keyboard",
            "Keys bound in the scene reach game logic as actions (press, hold, release) and replay",
            checks::keyboard,
        ),
        (
            "input.mouse",
            "Mouse position in world units and mouse buttons reach game logic and replay",
            checks::mouse,
        ),
        (
            "input.gamepad",
            "Gamepad buttons and sticks, recorded in replays",
            checks::gamepad,
        ),
        (
            "input.rebinding",
            "Players rebind actions; the bindings save and load",
            checks::rebinding,
        ),
        (
            "audio.play",
            "Sound effects and looping music play from WAV files and built-in synth sounds",
            checks::audio_play,
        ),
        (
            "audio.log",
            "Every sound played is logged by frame, the same on every run, so tests can check it",
            checks::audio_log,
        ),
        (
            "audio.mixing",
            "Volume, pan and buses, and 64 loud sounds at once without clipping",
            checks::audio_mixing,
        ),
        (
            "assets.png",
            "PNG images load with clear errors for bad files",
            checks::png,
        ),
        (
            "assets.gltf",
            "glTF 2.0 sample models load",
            checks::gltf_samples,
        ),
        (
            "assets.audio",
            "WAV and OGG files load",
            checks::audio_files,
        ),
        (
            "assets.hot_reload",
            "Images and sounds reload when their files change",
            checks::asset_hot_reload,
        ),
        (
            "physics.sensors",
            "Sensors report touches and don't block",
            checks::sensors,
        ),
        (
            "physics.joints",
            "Revolute, prismatic and fixed joints hold a hanging chain of 20 links",
            checks::joints,
        ),
        (
            "physics.queries",
            "Raycasts and shape casts return the nearest hit, deterministically",
            checks::queries,
        ),
        (
            "ui.widgets",
            "Buttons, labels, sliders and lists that work with mouse, keyboard and gamepad",
            checks::ui_widgets,
        ),
        (
            "ui.fonts",
            "TTF fonts with fallback for missing characters",
            checks::ui_fonts,
        ),
        (
            "ui.layout",
            "Anchored layout that keeps working at 4:3, 16:9 and 21:9",
            checks::ui_layout,
        ),
        (
            "scenes.round_trip",
            "Load, save and load again give the same world and text",
            checks::round_trip,
        ),
        (
            "scenes.prefabs",
            "A scene can include another scene and override fields",
            checks::prefabs,
        ),
        (
            "scenes.save_game",
            "A running game saves and loads mid-play, and the hash matches",
            checks::save_game,
        ),
        (
            "scenes.noira",
            "Games in Noira match their recordings, exported or not",
            checks::noira_exports,
        ),
        (
            "agent.mcp",
            "`noir mcp` does the MCP handshake and lists its tools",
            checks::mcp,
        ),
        (
            "agent.game_size",
            "Every finished exam game is under 200 non-blank lines of its own Rust",
            checks::game_size,
        ),
        (
            "agent.docs",
            "Every public API item has docs, and docs/api.md covers every component and command",
            checks::agent_docs,
        ),
        (
            "agent.api_size",
            "What an agent reads first is short: docs/noira.md for a game in Noira under 12 KB (about 3,000 tokens), docs/api.md for one in Rust under 16 KB",
            checks::api_size,
        ),
        (
            "agent.golden_images",
            "Every exam game has golden screenshots that a run compares against",
            checks::golden_images,
        ),
        (
            "prod.changelog",
            "A changelog entry for every release",
            checks::changelog,
        ),
        (
            "prod.examples",
            "A runnable example for every feature",
            checks::examples,
        ),
        (
            "prod.agent_docs",
            "The docs work as written: every scene and replay example loads, every Rust example compiles, every component, control command and prelude item is named, and docs/README.md links every page",
            checks::agent_docs_pages,
        ),
        (
            "agent.rebuild",
            "After a code change, a game rebuilds in under 10 s",
            checks::rebuild,
        ),
        (
            "stability.soak",
            "A one-hour run keeps memory flat and frame time steady",
            checks::soak,
        ),
        (
            "stability.gpu_loss",
            "Losing the GPU or minimizing the window recovers without a crash",
            checks::gpu_loss,
        ),
        (
            "stability.fuzz",
            "20,000 mutated scene and replay files: no panics",
            checks::fuzz,
        ),
        (
            "2d.textures",
            "PNG sprites load from a scene file and draw pixel-exact (nearest filtering)",
            checks::textures,
        ),
        (
            "2d.rotation",
            "Sprites draw rotated by their Angle",
            checks::rotation,
        ),
        (
            "2d.layers",
            "Draw order by layer and y-sort",
            checks::layers,
        ),
        (
            "2d.camera",
            "A follow camera with bounds, zoom and screen shake, same output in replays",
            checks::camera2d,
        ),
        (
            "2d.lighting",
            "Point lights with falloff over sprites",
            checks::lighting2d,
        ),
        (
            "2d.animation",
            "Sprite-sheet animation plays at its frame times and is deterministic in replays",
            checks::animation,
        ),
        (
            "2d.particles",
            "Particle emitters with lifetime, velocity, color over life",
            checks::particles,
        ),
        (
            "bench.particles",
            "100,000 particles update and draw at 60 fps",
            checks::particles_bench,
        ),
        (
            "3d.meshes",
            "A glTF mesh loads and draws with a perspective camera",
            checks::meshes,
        ),
        (
            "3d.camera",
            "Orbit and first-person cameras",
            checks::cameras,
        ),
        (
            "3d.physics",
            "3D box stack and ball pit pass like the 2D ones, deterministically",
            checks::physics3d,
        ),
        (
            "3d.lights",
            "Directional, point and spot lights",
            checks::lights,
        ),
        (
            "3d.culling",
            "Frustum culling: off-screen objects cost no draw calls",
            checks::culling,
        ),
        (
            "3d.lod",
            "Level-of-detail switching by distance",
            checks::lod,
        ),
        (
            "3d.shadows",
            "Shadow maps with cascades for the directional light",
            checks::shadows,
        ),
        (
            "3d.skybox",
            "Skybox and image-based lighting",
            checks::skybox,
        ),
        (
            "3d.post",
            "HDR, tone mapping, bloom and anti-aliasing (FXAA or MSAA)",
            checks::post,
        ),
        (
            "3d.pbr",
            "Metallic-roughness PBR materials match the glTF spec's BRDF, as the sample viewer implements it, within a small tolerance",
            checks::pbr,
        ),
        (
            "3d.skinning",
            "A skinned glTF model plays its animations",
            checks::skinning,
        ),
        (
            "3d.instancing",
            "100,000 instanced cubes at 60 fps",
            checks::instancing,
        ),
        (
            "2d.tilemap",
            "A 256x256 tilemap from a text file draws at 60 fps, with per-tile collision",
            checks::tilemap,
        ),
        (
            "platform.windows",
            "`noir run` and the exam work on Windows",
            checks::platform,
        ),
        (
            "platform.web",
            "Games build for the web and run in a browser",
            checks::platform_web,
        ),
        (
            "platform.android",
            "Games build an APK that runs on a device",
            checks::platform_android,
        ),
        (
            "platform.export",
            "`noir export` packages a game for each platform",
            checks::platform_export,
        ),
    ] {
        v.push(Item {
            id,
            title,
            planned: None,
            run,
        });
    }
    for (id, title) in GAMES {
        v.push(Item {
            id,
            title,
            planned: None,
            run: game_item,
        });
    }
    for &(id, title, missing) in PLANNED {
        v.push(Item {
            id,
            title,
            planned: Some(missing),
            run: planned,
        });
    }
    // Linux passes when the exam runs there, or when CI passed it for this commit.
    for item in &mut v {
        if item.id == "platform.linux" {
            item.run = checks::platform;
            item.planned = None;
        }
        if item.id == "core.cross_os" {
            item.run = checks::cross_os;
            item.planned = None;
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|i| seen.insert(i.id));
    v.sort_by_key(|i| {
        CATEGORIES
            .iter()
            .position(|c| i.id.starts_with(&format!("{c}.")))
            .unwrap_or(usize::MAX)
    });
    v
}

fn planned(_: &Ctx, _: &str) -> Outcome {
    fail("", "not built yet")
}

/// Score groups, in the order the scorecard prints them.
const CATEGORIES: [&str; 17] = [
    "core",
    "bench",
    "speed",
    "text",
    "physics",
    "2d",
    "3d",
    "audio",
    "input",
    "ui",
    "assets",
    "scenes",
    "agent",
    "stability",
    "platform",
    "games",
    "prod",
];

/// Games from the 20 Games Challenge list, as `games.<dir>`.
const GAMES: [(&str, &str); 11] = [
    ("games.pong", "Pong: win a match to 5 against the computer"),
    ("games.flappy", "Flappy-style: pass 10 pipes"),
    ("games.breakout", "Breakout: clear all 60 bricks"),
    ("games.runner", "Jetpack-style runner: travel 1000 units"),
    (
        "games.invaders",
        "Space Invaders-style: clear the first wave",
    ),
    ("games.frogger", "Frogger-style: get a frog home"),
    ("games.asteroids", "Asteroids-style: clear the first field"),
    ("games.platformer", "Platformer: reach the goal flag"),
    ("games.platformer_3d", "3D platformer: reach the goal"),
    ("games.kart", "Kart racer: finish 3 laps"),
    ("games.arena", "FPS arena: clear a wave of bots"),
];

pub fn main(args: &[String]) -> ExitCode {
    let mut only = String::new();
    if args.iter().any(|a| a == "--list") {
        for i in items() {
            println!("{:<22} {}", i.id, i.title);
        }
        return ExitCode::SUCCESS;
    }
    let mut games = PathBuf::from("games");
    let mut result = PathBuf::from("exam-result.json");
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let value = it.next();
        match (arg.as_str(), value) {
            ("--only", Some(v)) => only = v.clone(),
            ("--games", Some(v)) => games = v.into(),
            ("--result", Some(v)) => result = v.into(),
            ("-h" | "--help", _) => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            (a, _) => {
                eprintln!("error: unknown or incomplete option `{a}`.\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }

    // A typo in --only used to run nothing and exit 0 (TOOLS-9).
    if !items().iter().any(|i| i.id.starts_with(&only)) {
        eprintln!("error: no exam item starts with `{only}`. `noir exam --list` shows them all.");
        return ExitCode::from(2);
    }
    let ctx = Ctx { games };
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!("NoirEngine exam ({profile} build)\n");
    let mut rows = Vec::new();
    let mut passed = 0;
    let mut retried = 0;
    for item in items().into_iter().filter(|i| i.id.starts_with(&only)) {
        let mut start = Instant::now();
        let mut out = (item.run)(&ctx, item.id);
        if worth_a_second_run(item.id, &out) {
            let first = std::mem::take(&mut out.metric);
            // A moment for a passing burst of load (a build, an update) to settle.
            std::thread::sleep(std::time::Duration::from_secs(2));
            start += std::time::Duration::from_secs(2);
            out = (item.run)(&ctx, item.id);
            out.metric = format!("{} (second run; the first: {first})", out.metric);
            retried += usize::from(out.pass);
        }
        if let Some(missing) = item.planned {
            out.reason = Some(format!("not built yet. Needs {missing}."));
        }
        let secs = start.elapsed().as_secs_f64();
        passed += usize::from(out.pass);
        let status = if out.pass { "PASS" } else { "FAIL" };
        match (&out.reason, out.metric.is_empty()) {
            (Some(r), true) => println!("{status}  {:<20} {r}", item.id),
            (Some(r), false) => println!(
                "{status}  {:<20} {}\n      {:<20} {r}",
                item.id, out.metric, ""
            ),
            (None, _) => println!("{status}  {:<20} {}", item.id, out.metric),
        }
        rows.push(json!({
            "id": item.id,
            "title": item.title,
            "status": status.to_lowercase(),
            "metric": out.metric,
            "reason": out.reason,
            "seconds": (secs * 1000.0).round() / 1000.0,
        }));
    }
    let total = rows.len();
    let mut by_cat = serde_json::Map::new();
    println!("\nBy category:");
    for c in CATEGORIES {
        let of: Vec<_> = rows
            .iter()
            .filter(|r| {
                r["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with(&format!("{c}.")))
            })
            .collect();
        if of.is_empty() {
            continue;
        }
        let ok = of.iter().filter(|r| r["status"] == "pass").count();
        println!("  {c:<10} {ok}/{}", of.len());
        by_cat.insert(c.into(), json!({ "passed": ok, "total": of.len() }));
    }
    if retried > 0 {
        println!("\nScore: {passed}/{total} ({retried} passed on a second run)");
    } else {
        println!("\nScore: {passed}/{total}");
    }
    let report = json!({
        "score": { "passed": passed, "total": total, "passed_on_second_run": retried },
        "categories": by_cat,
        "profile": profile,
        "engine_version": env!("CARGO_PKG_VERSION"),
        "items": rows,
    });
    if let Err(e) = std::fs::write(&result, format!("{report:#}\n")) {
        eprintln!(
            "error: cannot write `{}`: {e}. Pass --result with a writable path.",
            result.display()
        );
        return ExitCode::from(2);
    }
    if passed == total {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn determinism(_: &Ctx, _: &str) -> Outcome {
    let a = sample::run(42, 600).state_hash();
    let b = sample::run(42, 600).state_hash();
    let metric = format!("seed 42 x 600 frames: {a:016x}");
    if a != b {
        fail(metric, format!("two runs differ ({a:016x} vs {b:016x})"))
    } else if a != SAMPLE_GOLDEN {
        fail(
            metric,
            format!("expected the golden hash {SAMPLE_GOLDEN:016x}"),
        )
    } else {
        pass(metric)
    }
}

fn replay_check(_: &Ctx, _: &str) -> Outcome {
    let inputs = vec![(100, "reverse".to_string()), (250, "spawn".to_string())];
    let schedule = sample::schedule();
    let mut w = sample::world(42);
    let Ok(checkpoints) = replay::run(&mut w, &schedule, 300, &inputs, 60, &[]) else {
        return fail("", "recording failed");
    };
    let rec = Replay {
        seed: 42,
        frames: 300,
        checkpoint_every: 60,
        inputs,
        steps: Vec::new(),
        checkpoints,
        saved: Vec::new(),
        goals: Vec::new(),
    };
    let Ok(parsed) = Replay::parse(&rec.to_text()) else {
        return fail("", "the replay file did not parse back");
    };
    let mut again = sample::world(42);
    if replay::run(
        &mut again,
        &schedule,
        300,
        &parsed.inputs,
        60,
        &parsed.checkpoints,
    )
    .is_err()
    {
        return fail("", "the replay diverged from its own recording");
    }
    let mut tampered = parsed.inputs.clone();
    tampered[0].0 = 101;
    let mut bad = sample::world(42);
    match replay::run(&mut bad, &schedule, 300, &tampered, 60, &parsed.checkpoints) {
        Err(d) if d.frame == 120 => pass("replay matched; input moved 1 frame caught at frame 120"),
        Err(d) => fail(
            "",
            format!("tampered replay caught at frame {}, expected 120", d.frame),
        ),
        Ok(_) => fail("", "a tampered replay passed"),
    }
}

fn control_check(_: &Ctx, _: &str) -> Outcome {
    let mut g = Game::new(
        crate::game::Content::Sample,
        sample::world(42),
        None,
        &[],
        60,
        &[],
        true,
    );
    for req in [
        r#"{"cmd":"step","frames":100}"#,
        r#"{"cmd":"press","key":"R"}"#,
        r#"{"cmd":"step","frames":200}"#,
    ] {
        if g.handle(req)["ok"] != json!(true) {
            return fail("", format!("request {req} failed"));
        }
    }
    for bad in [
        r#"{"cmd":"screenshot","path":"C:/Windows/x.png"}"#,
        r#"{"cmd":"screenshot","path":"../x.png"}"#,
        r#"{"cmd":"screenshot","path":"/tmp/x.png"}"#,
    ] {
        let reply = g.handle(bad);
        if reply["ok"] != json!(false) || !reply.to_string().contains("leaves") {
            return fail("", format!("{bad} must be refused, got {reply}"));
        }
    }
    if let Err(e) = control_guards() {
        return fail("", e);
    }
    let driven = g.world.state_hash();
    let replayed = {
        let mut w = sample::world(42);
        let _ = replay::run(
            &mut w,
            &sample::schedule(),
            300,
            &[(100, "reverse".into())],
            60,
            &[],
        );
        w.state_hash()
    };
    if driven == replayed {
        pass(format!(
            "press R at frame 100: {driven:016x} both ways; screenshots outside their folder, a web page's POST and an endless line are refused"
        ))
    } else {
        fail(
            "",
            format!("driven {driven:016x} vs replayed {replayed:016x}"),
        )
    }
}

/// A web page's POST to the control port, whose body is a valid request,
/// must close the connection without running it, and a line longer than
/// the limit must be refused, not buffered.
fn control_guards() -> Result<(), String> {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::{Arc, Mutex};
    let listener = crate::control::bind("127.0.0.1:0".parse().expect("an address"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let ran = Arc::new(Mutex::new(Vec::new()));
    let seen = ran.clone();
    crate::control::serve(listener, move |inc| {
        seen.lock().unwrap().push(inc.line.clone());
        inc.reply.send(r#"{"ok":true}"#.into()).is_ok()
    });
    let talk = |payload: &[u8]| -> Result<String, String> {
        let mut s = std::net::TcpStream::connect(addr).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        // A refused write is fine: the server may close mid-way.
        let _ = s.write_all(payload);
        let _ = s.shutdown(std::net::Shutdown::Write);
        let mut out = String::new();
        let _ = BufReader::new(s).read_line(&mut out);
        Ok(out)
    };
    let post = "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: text/plain\r\n\r\n{\"cmd\":\"quit\"}\n";
    let reply = talk(post.as_bytes())?;
    let long = talk(&vec![b'x'; crate::control::MAX_LINE + 10])?;
    let ok = talk(b"{\"cmd\":\"state\"}\n")?;
    let ran = ran.lock().unwrap().clone();
    if !reply.is_empty() || ran.iter().any(|l| l.contains("quit")) {
        return Err(format!(
            "a web page's POST got through: {reply:?}, ran {ran:?}"
        ));
    }
    if !long.contains("over") || ran.iter().any(|l| l.starts_with('x')) {
        return Err(format!("an over-long line wasn't refused: {long:?}"));
    }
    if !ok.contains("true") || ran.len() != 1 {
        return Err(format!(
            "a plain request failed after them: {ok:?}, ran {ran:?}"
        ));
    }
    Ok(())
}

fn gpu() -> Result<Offscreen, Outcome> {
    Offscreen::new(640, 360).map_err(|e| fail("", e.0))
}

fn screenshot(_: &Ctx, _: &str) -> Outcome {
    let mut o = match gpu() {
        Ok(o) => o,
        Err(f) => return f,
    };
    let frame = sample_frame(&sample::run(42, 60));
    match (o.render(&frame), o.render(&frame)) {
        (Ok(a), Ok(b)) if a == b && a.len() == 640 * 360 * 4 => pass(format!(
            "640x360, pixel hash {:016x} on {}",
            pixel_hash(&a),
            o.gpu.adapter_name()
        )),
        (Ok(_), Ok(_)) => fail("", "two renders of one state differ"),
        (Err(e), _) | (_, Err(e)) => fail("", e.0),
    }
}

/// Renders a score line and counts the pixels in the text color: each lit
/// font pixel must cover exactly (size x 2)^2 screen pixels.
fn text_render(_: &Ctx, _: &str) -> Outcome {
    let mut o = match gpu() {
        Ok(o) => o,
        Err(f) => return f,
    };
    let scene = "noir-scene 1\n[score]\nPosition x=160 y=90\nText text=\"SCORE 1234 : HI 99\" size=2 color=#ffffff\n";
    let s = match noir_core::scene::load(scene, &crate::game::registry(), 0) {
        Ok(s) => s,
        Err(e) => return fail("", e.to_string()),
    };
    let px = match o.render(&noir_render::scene_frame(&s.world, s.view, s.clear)) {
        Ok(px) => px,
        Err(e) => return fail("", e.0),
    };
    let white = px
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[..3] == [255, 255, 255])
        .count() as u32;
    let want = noir_render::font::lit_pixels("SCORE 1234 : HI 99") * 16;
    let metric = format!("\"SCORE 1234 : HI 99\": {white} white pixels, font says {want}");
    if white == want {
        pass(metric)
    } else {
        fail(
            metric,
            "the text drew different pixels than the font defines.",
        )
    }
}

/// Doubles the sprite count until a frame (simulate + draw + GPU finish)
/// takes longer than 1/60 s; reports the largest count that kept up.
fn sprites(_: &Ctx, _: &str) -> Outcome {
    let mut o = match gpu() {
        Ok(o) => o,
        Err(f) => return f,
    };
    let schedule = sample::schedule();
    let mut best = 0;
    let mut slowest = Duration::ZERO;
    let mut n = 1000;
    let slow = loop {
        let mut world = sample::world_with(1, n);
        let mut times = Vec::new();
        for i in 0..35 {
            let t = Instant::now();
            schedule.run_frame(&mut world);
            if let Err(e) = o.draw(&sample_frame(&world)) {
                return fail("", e.0);
            }
            if i >= 5 {
                times.push(t.elapsed());
            }
        }
        times.sort();
        let median = times[times.len() / 2];
        if median > FRAME_BUDGET {
            break Some((n, median));
        }
        best = n;
        slowest = times[times.len() - 1];
        if n >= 1 << 20 {
            break None;
        }
        n *= 2;
    };
    let mut metric = format!(
        "{best} sprites at 60 fps on {}, slowest frame {:.1} ms",
        o.gpu.adapter_name(),
        slowest.as_secs_f64() * 1000.0
    );
    if let Some((n, t)) = slow {
        metric += &format!(" ({n} took {:.1} ms a frame)", t.as_secs_f64() * 1000.0);
    }
    if best >= SPRITE_TARGET {
        pass(metric)
    } else {
        let hint = if cfg!(debug_assertions) {
            " This is a debug build; run the exam with --release."
        } else {
            ""
        };
        fail(metric, format!("needs at least {SPRITE_TARGET}.{hint}"))
    }
}

/// State hash of the ball pit after 300 frames. Rapier's enhanced
/// determinism makes it the same on every machine (checked on Windows
/// debug and release and on Linux).
const PHYSICS_GOLDEN: u64 = 0x8ff3_5158_9110_de8d;

fn physics(_: &Ctx, id: &str) -> Outcome {
    use noir_core::components::{Position, Velocity};
    use noir_physics::bench;

    let speed = |w: &noir_core::World, es: &[noir_core::Entity]| {
        es.iter()
            .filter_map(|e| w.get::<Velocity>(*e))
            .map(|v| v.x.hypot(v.y))
            .fold(0.0f32, f32::max)
    };
    let run = |w: &mut noir_core::World, frames| {
        let t = Instant::now();
        bench::schedule().run_frames(w, frames);
        t.elapsed().as_secs_f64() * 1000.0 / frames as f64
    };
    match id {
        "physics.box_stack" | "physics.pyramid" => {
            let (size, (mut w, boxes)) = if id == "physics.box_stack" {
                (10.0, bench::box_stack(10))
            } else {
                (6.0, bench::pyramid(20))
            };
            let start: Vec<Position> = boxes
                .iter()
                .map(|e| *w.get::<Position>(*e).unwrap())
                .collect();
            let ms = run(&mut w, 600);
            let (mut drift, mut sink) = (0.0f32, 0.0f32);
            for (e, s) in boxes.iter().zip(&start) {
                let p = w.get::<Position>(*e).unwrap();
                drift = drift.max((p.x - s.x).abs());
                sink = sink.max(p.y - s.y);
            }
            let height =
                bench::GROUND_Y - start.iter().map(|p| p.y).fold(f32::MAX, f32::min) + size / 2.0;
            let v = speed(&w, &boxes);
            let metric = format!(
                "{} boxes after 10 s: drifted {drift:.2} sideways, sank {sink:.2} of {height:.0}, fastest {v:.2}/s, {ms:.2} ms a step",
                boxes.len()
            );
            // Contacts give a little under load, so a box counts as fallen
            // once it ends half its own size or more from where it started.
            if drift < size / 2.0 && sink < size / 2.0 && v < 1.0 {
                pass(metric)
            } else {
                fail(
                    metric,
                    "a box fell or slid half its size or more; the boxes should stay standing where they started.",
                )
            }
        }
        "physics.ball_pit" => {
            let (mut w, balls) = bench::ball_pit(500);
            let ms = run(&mut w, 900);
            let outside = balls
                .iter()
                .filter(|e| {
                    let p = w.get::<Position>(**e).unwrap();
                    !(102.0..=218.0).contains(&p.x) || p.y > bench::GROUND_Y
                })
                .count();
            let v = speed(&w, &balls);
            let metric = format!(
                "500 balls after 15 s: {outside} outside the pit, fastest {v:.2}/s, {ms:.2} ms a step"
            );
            if outside == 0 && v < 5.0 {
                pass(metric)
            } else {
                fail(metric, "every ball should end up resting inside the pit.")
            }
        }
        _ => {
            let hash = || {
                let (mut w, _) = bench::ball_pit(500);
                bench::schedule().run_frames(&mut w, 300);
                w.state_hash()
            };
            let (a, b) = (hash(), hash());
            let metric = format!("ball pit x 300 frames: {a:016x}");
            if a != b {
                fail(metric, format!("two runs differ ({a:016x} vs {b:016x})"))
            } else if a != PHYSICS_GOLDEN {
                fail(
                    metric,
                    format!("expected the golden hash {PHYSICS_GOLDEN:016x}"),
                )
            } else {
                pass(metric)
            }
        }
    }
}

fn game_item(ctx: &Ctx, id: &str) -> Outcome {
    let name = id.trim_start_matches("games.");
    let dir = ctx.games.join(name);
    if !dir.join("Cargo.toml").is_file() {
        return fail(
            "",
            format!(
                "no game project at {} yet. Make one with `noir new {}`.",
                dir.display(),
                dir.display()
            ),
        );
    }
    let (replay, goal) = (dir.join("exam.replay"), dir.join("exam.goal"));
    let Ok(goal) = std::fs::read_to_string(&goal) else {
        return fail(
            "",
            format!(
                "{} has no exam.goal yet: the dump lines that prove the goal was reached.",
                dir.display()
            ),
        );
    };
    if !replay.is_file() {
        return fail(
            "",
            format!(
                "{} has no exam.replay yet: a recording that reaches the goal.",
                dir.display()
            ),
        );
    }
    let exe = match build_game(&dir) {
        Ok(exe) => exe,
        Err(e) => return fail("", e),
    };
    let result = std::env::temp_dir().join(format!("noir-exam-{name}.json"));
    let out = std::process::Command::new(&exe)
        .args(["run", "--headless", "--dump", "--replay"])
        .arg(&replay)
        .arg("--result")
        .arg(&result)
        .output();
    let out = match out {
        Ok(o) => o,
        Err(e) => return fail("", format!("cannot start {}: {e}", exe.display())),
    };
    let dump = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let why = std::fs::read_to_string(&result).unwrap_or_default();
        return fail("", format!("the replay failed: {}", why.trim()));
    }
    let missing: Vec<&str> = goal
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| !dump.lines().any(|d| d.trim() == *l))
        .collect();
    let frames = dump
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("frame "))
        .unwrap_or("?");
    if missing.is_empty() {
        pass(format!(
            "replay reached the goal at frame {frames}, checkpoints matched"
        ))
    } else {
        fail(
            format!("replay ran {frames} frames"),
            format!(
                "goal not reached; missing from the final state: {}",
                missing.join(" | ")
            ),
        )
    }
}

/// Builds a game crate in release mode and returns its executable.
pub fn build_game(dir: &std::path::Path) -> Result<PathBuf, String> {
    build_in(dir, None)
}

/// What to do about a build that stopped for want of the Linux sound or gamepad
/// headers, or nothing for any other error.
fn missing_packages(err: &str) -> &'static str {
    let stopped = ["alsa-sys", "libudev-sys"]
        .iter()
        .any(|c| err.contains(&format!("custom build command for `{c}")));
    if stopped {
        " / Sound and gamepads need two system packages: on Debian or Ubuntu, run `sudo apt install build-essential pkg-config libasound2-dev libudev-dev`. To build without them, add `default-features = false` to `noir_cli` in the game's Cargo.toml."
    } else {
        ""
    }
}

/// [`build_game`], with cargo's files in `target` if it's given.
pub(crate) fn build_in(dir: &Path, target: Option<&Path>) -> Result<PathBuf, String> {
    let mut cargo = std::process::Command::new("cargo");
    if let Some(target) = target {
        cargo.env("CARGO_TARGET_DIR", target);
    }
    let out = cargo
        .args([
            "build",
            "--release",
            "--message-format=json",
            "--manifest-path",
        ])
        .arg(dir.join("Cargo.toml"))
        .output()
        .map_err(|e| {
            format!("cannot run cargo to build the game: {e}. Install Rust from rustup.rs.")
        })?;
    let bins: Vec<(PathBuf, bool)> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["reason"] == "compiler-artifact")
        .filter_map(|m| {
            let exe = PathBuf::from(m["executable"].as_str()?);
            let main = Path::new(m["target"]["src_path"].as_str().unwrap_or(""))
                .ends_with(Path::new("src").join("main.rs"));
            Some((exe, main))
        })
        .collect();
    // The game is the src/main.rs binary, not a helper in src/bin (TOOLS-3).
    let exe = bins
        .iter()
        .find(|(_, main)| *main)
        .or(bins.last())
        .map(|(e, _)| e.clone());
    match exe {
        Some(exe) if out.status.success() => Ok(exe),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            let tail: Vec<&str> = err.lines().rev().take(6).collect();
            Err(format!(
                "the game doesn't build: {}{}",
                tail.into_iter().rev().collect::<Vec<_>>().join(" / "),
                missing_packages(&err)
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_items_pass_without_a_gpu() {
        let ctx = Ctx {
            games: "games".into(),
        };
        for f in [determinism, replay_check, control_check] {
            let out = f(&ctx, "core");
            assert!(out.pass, "{:?}", out.reason);
        }
    }

    #[test]
    fn timed_items_exist() {
        let ids: Vec<&str> = items().iter().map(|i| i.id).collect();
        for id in TIMED {
            assert!(ids.contains(&id), "{id} isn't an exam item");
        }
    }

    #[test]
    fn missing_features_fail_with_a_reason() {
        let ctx = Ctx {
            games: "nowhere".into(),
        };
        let pong = game_item(&ctx, "games.pong").reason.unwrap();
        assert!(pong.contains("nowhere") && pong.contains("pong"), "{pong}");
        let ids: Vec<_> = items().iter().map(|i| i.id).collect();
        assert!(ids.len() > 80, "{}", ids.len());
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
        // Only a timed item that failed after measuring runs again.
        let slow = fail("p99 9 ms", "over the bar");
        assert!(worth_a_second_run("bench.frame_time", &slow));
        assert!(!worth_a_second_run("bench.frame_time", &fail("", "no GPU")));
        assert!(!worth_a_second_run("render.basic", &slow));
        assert!(!worth_a_second_run("bench.frame_time", &pass("p99 1 ms")));
        // Every item belongs to a category the scorecard prints.
        for id in &ids {
            assert!(
                CATEGORIES.iter().any(|c| id.starts_with(&format!("{c}."))),
                "{id}"
            );
        }
        assert!(ids.contains(&"games.pong"));
    }
}
