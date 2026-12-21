//! `noir exam`: a fixed list of checks that says what the engine can do.
//!
//! Each item runs headless and reports pass or fail, a metric and a reason.
//! An item for a feature the engine lacks fails and names the missing
//! feature, so the scorecard doubles as the to-do list.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use noir_core::replay::{self, Replay};
use noir_core::sample;
use noir_render::{Offscreen, pixel_hash, sample_frame};
use serde_json::json;

use crate::game::Game;

/// The sample's state hash for seed 42 after 600 frames. It must match on
/// every machine; a change means the simulation changed.
const SAMPLE_GOLDEN: u64 = 0x7c8c_e898_c8ec_7b13;
/// Sprites that must render at 60 fps for `speed.sprites` to pass.
const SPRITE_TARGET: usize = 10_000;
const FRAME_BUDGET: Duration = Duration::from_nanos(1_000_000_000 / 60);

pub const USAGE: &str = "\
Usage: noir exam [--only PREFIX] [--games DIR] [--result FILE]

Runs every exam item headless, prints a scorecard and writes the result
JSON (default exam-result.json). Run a release build for the speed items:
  cargo run --release -p noir_cli -- exam

  --only PREFIX   Run only items whose id starts with PREFIX, e.g. physics
  --games DIR     Where game projects live (default games)
  --result FILE   Where to write the result JSON

Exit codes: 0 every item passed, 1 some item failed, 2 bad usage.";

struct Ctx {
    games: PathBuf,
}

struct Outcome {
    pass: bool,
    metric: String,
    reason: Option<String>,
}

fn pass(metric: impl Into<String>) -> Outcome {
    Outcome {
        pass: true,
        metric: metric.into(),
        reason: None,
    }
}

fn fail(metric: impl Into<String>, reason: impl Into<String>) -> Outcome {
    Outcome {
        pass: false,
        metric: metric.into(),
        reason: Some(reason.into()),
    }
}

struct Item {
    id: &'static str,
    title: &'static str,
    run: fn(&Ctx, &str) -> Outcome,
}

fn items() -> Vec<Item> {
    let mut v = vec![
        Item {
            id: "core.determinism",
            title: "Same seed, same state hash, on every machine",
            run: determinism,
        },
        Item {
            id: "core.replay",
            title: "Recorded inputs replay; a changed input is caught at the right frame",
            run: replay_check,
        },
        Item {
            id: "core.control",
            title: "A driven session equals the same inputs replayed",
            run: control_check,
        },
        Item {
            id: "core.screenshot",
            title: "Headless screenshots, same pixels for the same state",
            run: screenshot,
        },
        Item {
            id: "speed.sprites",
            title: "Sprite stress (bunnymark-style): sprites at 60 fps",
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
            run: needs_physics,
        });
    }
    for (id, title) in GAMES {
        v.push(Item {
            id,
            title,
            run: game_item,
        });
    }
    v
}

/// Games from the 20 Games Challenge list, as `games.<dir>`.
const GAMES: [(&str, &str); 8] = [
    ("games.pong", "Pong: first to 3 points wins"),
    ("games.flappy", "Flappy-style: pass 10 pipes"),
    ("games.breakout", "Breakout: clear the first wall"),
    ("games.runner", "Jetpack-style runner: travel 1000 units"),
    (
        "games.invaders",
        "Space Invaders-style: clear the first wave",
    ),
    ("games.frogger", "Frogger-style: get a frog home"),
    ("games.asteroids", "Asteroids-style: clear the first field"),
    ("games.platformer", "Platformer: reach the goal flag"),
];

pub fn main(args: &[String]) -> ExitCode {
    let mut only = String::new();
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

    let ctx = Ctx { games };
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!("NoirEngine exam ({profile} build)\n");
    let mut rows = Vec::new();
    let mut passed = 0;
    for item in items().into_iter().filter(|i| i.id.starts_with(&only)) {
        let start = Instant::now();
        let out = (item.run)(&ctx, item.id);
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
    println!("\nScore: {passed}/{total}");
    let report = json!({
        "score": { "passed": passed, "total": total },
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
        checkpoints,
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
        pass(format!("press R at frame 100: {driven:016x} both ways"))
    } else {
        fail(
            "",
            format!("driven {driven:016x} vs replayed {replayed:016x}"),
        )
    }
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

/// Doubles the sprite count until a frame (simulate + draw + GPU finish)
/// takes longer than 1/60 s; reports the largest count that kept up.
fn sprites(_: &Ctx, _: &str) -> Outcome {
    let mut o = match gpu() {
        Ok(o) => o,
        Err(f) => return f,
    };
    let schedule = sample::schedule();
    let mut best = 0;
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
        if n >= 1 << 20 {
            break None;
        }
        n *= 2;
    };
    let mut metric = format!("{best} sprites at 60 fps on {}", o.gpu.adapter_name());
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

fn needs_physics(_: &Ctx, _: &str) -> Outcome {
    fail(
        "",
        "needs 2D physics: rigid bodies, colliders and contacts (planned: Rapier 2D, deterministic).",
    )
}

fn game_item(ctx: &Ctx, id: &str) -> Outcome {
    let dir = ctx.games.join(id.trim_start_matches("games."));
    if !dir.is_dir() {
        return fail(
            "",
            format!(
                "no game project at {} yet. Needs game projects and text scenes (`noir new`), then the game.",
                dir.display()
            ),
        );
    }
    // shortcut: the exam can't play games until projects can be launched; wire it up with `noir new`.
    fail(
        "",
        format!(
            "found {}, but the exam can't run game projects yet.",
            dir.display()
        ),
    )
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
    fn missing_features_fail_with_a_reason() {
        let ctx = Ctx {
            games: "nowhere".into(),
        };
        assert!(
            needs_physics(&ctx, "physics.box_stack")
                .reason
                .unwrap()
                .contains("physics")
        );
        let pong = game_item(&ctx, "games.pong").reason.unwrap();
        assert!(pong.contains("nowhere") && pong.contains("pong"), "{pong}");
        let ids: Vec<_> = items().iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), 17);
        assert!(ids.contains(&"games.pong"));
    }
}
