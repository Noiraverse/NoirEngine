//! `noir`: the NoirEngine command-line toolchain.
//!
//! Every run is made for machines first: it never prompts, logs JSON lines,
//! records the seed and writes a result file, pass or fail.

use std::fs;
use std::io::Write;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc;

mod control;
mod exam;
mod exam_checks;
mod exam_plan;
mod game;
mod mcp;
mod window;

use game::{Content, Game, SHOT_SIZE, Shot, take_shot};
use noir_core::World;
use noir_core::replay::{self, Divergence, Replay};

/// The NoirEngine icon: window icon and MCP server icon.
const ICON_PNG: &[u8] = include_bytes!("../../../assets/logo/noirengine_icon.png");

/// The NoirEngine mark (assets/logo/noirengine_icon_16.aseprite) in half blocks.
const LOGO: &str = "   ▄▄ ████▄▄
  ▄███▀▀
████▀    ▄ ▄
 ███    ▄███     NoirEngine
████▄  █ ███  ▄
 ▀████▄█████▄█▀
  ▀██▀▀██▀▀▀
";

const USAGE: &str = "\
Usage: noir run [--headless] [--scene FILE] [options]
       noir new NAME
       noir mcp
       noir exam [--only PREFIX]

Commands:
  run    Run a scene file, or the built-in bouncing-boxes sample
  new    Create a game folder NAME with a starter main.scene
  mcp    Serve MCP over stdio so an AI agent can launch and drive games
  exam   Score the engine against a fixed list of checks (see noir exam --help)

Options for run:
  --scene FILE            Play a text scene (a folder means FILE/main.scene).
                          In a window, saving the file reloads it.
  --headless              Run without a window. Without it, a window opens:
                          R reverses, S spawns, D despawns, Esc quits.
  --frames N              Fixed 60 Hz steps to simulate (headless default 600;
                          in a window, close after N frames, else run until closed)
  --seed S                RNG seed, a non-negative integer (default 0)
  --checkpoint-every N    Take a state hash every N frames (default 60)
  --replay FILE           Feed inputs from FILE and check its checkpoints.
                          Seed, frames and checkpoint spacing come from FILE.
  --record FILE           Save seed, inputs and checkpoints to FILE
                          (in a window, the keys you pressed)
  --screenshot FRAME:PATH Headless only, repeatable: save a 640x360 PNG of the
                          state after FRAME frames (0 is the starting state)
  --control ADDR          Accept JSON commands on ADDR, a loopback address such
                          as 127.0.0.1:7777 (port 0 picks a free one; the
                          address is logged). Headless, the game then runs
                          only when told to `step`.
  --dump                  Print the final world state as text
  --log FILE              Write JSON log lines to FILE instead of stderr
  --result FILE           Where to write the result JSON (default noir-result.json)
  -h, --help              Show this help

Exit codes: 0 pass, 1 replay diverged, 2 bad usage or bad input file,
3 no window or GPU available.";

const DEFAULT_RESULT: &str = "noir-result.json";

#[derive(Debug, Default, PartialEq)]
struct RunArgs {
    headless: bool,
    frames: Option<u64>,
    seed: Option<u64>,
    checkpoint_every: Option<u64>,
    replay: Option<PathBuf>,
    record: Option<PathBuf>,
    dump: bool,
    log: Option<PathBuf>,
    result: Option<PathBuf>,
    screenshots: Vec<(u64, PathBuf)>,
    control: Option<SocketAddr>,
    scene: Option<PathBuf>,
}

/// Why a run failed, with the exit code to use.
struct Failure {
    code: u8,
    reason: String,
}

fn fail(code: u8, reason: impl Into<String>) -> Failure {
    Failure {
        code,
        reason: reason.into(),
    }
}

/// Everything that goes into the result file.
#[derive(Default)]
struct Report {
    seed: Option<u64>,
    frames: Option<u64>,
    final_hash: Option<u64>,
    checkpoints: Vec<(u64, u64)>,
    screenshots: Vec<Shot>,
    sounds: Vec<noir_core::audio::PlaySound>,
}

/// JSON-lines logger writing to stderr or a file.
struct Log(Box<dyn Write>);

impl Log {
    fn event(&mut self, event: &str, fields: &[(&str, String)]) {
        let mut line = format!("{{\"event\":{}", json_str(event));
        for (k, v) in fields {
            line += &format!(",{}:{v}", json_str(k));
        }
        // A failed log write must not change the run's outcome.
        let _ = writeln!(self.0, "{line}}}");
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '\n' => out += "\\n",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

fn json_opt(v: Option<u64>) -> String {
    v.map_or("null".into(), |n| n.to_string())
}

fn hex(h: u64) -> String {
    json_str(&format!("{h:016x}"))
}

fn result_json(report: &Report, code: u8, reason: Option<&str>) -> String {
    let checkpoints: Vec<String> = report
        .checkpoints
        .iter()
        .map(|(f, h)| format!("{{\"frame\":{f},\"hash\":{}}}", hex(*h)))
        .collect();
    let shots: Vec<String> = report
        .screenshots
        .iter()
        .map(|s| {
            format!(
                "{{\"frame\":{},\"path\":{},\"width\":{},\"height\":{},\"pixel_hash\":{}}}",
                s.frame,
                json_str(&s.path.display().to_string()),
                SHOT_SIZE.0,
                SHOT_SIZE.1,
                hex(s.pixel_hash)
            )
        })
        .collect();
    let sounds: Vec<String> = report
        .sounds
        .iter()
        .map(|s| {
            format!(
                "{{\"frame\":{},\"sound\":{},\"volume\":{},\"pan\":{},\"bus\":\"{}\"}}",
                s.frame,
                json_str(&s.sound),
                s.volume,
                s.pan,
                s.bus.name()
            )
        })
        .collect();
    format!(
        "{{\"status\":{},\"exit_code\":{code},\"reason\":{},\"seed\":{},\"frames\":{},\"final_hash\":{},\"checkpoints\":[{}],\"screenshots\":[{}],\"sounds\":[{}]}}\n",
        json_str(if code == 0 { "pass" } else { "fail" }),
        reason.map_or("null".into(), json_str),
        json_opt(report.seed),
        json_opt(report.frames),
        report.final_hash.map_or("null".into(), hex),
        checkpoints.join(","),
        shots.join(","),
        sounds.join(",")
    )
}

/// Value after `flag`, read before full parsing so even a usage error still
/// reaches the right log and result file.
fn early_value(args: &[String], flag: &str) -> Option<PathBuf> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(PathBuf::from)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("mcp") => return mcp::serve(),
        Some("exam") => return exam::main(&args[1..]),
        Some("new") => return new_game(&args[1..]),
        _ => {}
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{LOGO}\n{USAGE}");
        return ExitCode::SUCCESS;
    }

    let result_path = early_value(&args, "--result").unwrap_or_else(|| DEFAULT_RESULT.into());
    let mut log_error = None;
    let mut log = Log(match early_value(&args, "--log") {
        Some(path) => match fs::File::create(&path) {
            Ok(f) => Box::new(f),
            Err(e) => {
                log_error = Some(format!(
                    "cannot create log file `{}`: {e}. Check the folder exists and is writable.",
                    path.display()
                ));
                Box::new(std::io::stderr())
            }
        },
        None => Box::new(std::io::stderr()),
    });

    let mut report = Report::default();
    let outcome = match log_error {
        Some(reason) => Err(fail(2, reason)),
        None => run(&args, &mut log, &mut report),
    };
    let (code, reason) = match &outcome {
        Ok(()) => (0, None),
        Err(f) => (f.code, Some(f.reason.as_str())),
    };

    if let Some(r) = reason {
        eprintln!("error: {r}");
        if code == 2 {
            eprintln!("\n{USAGE}");
        }
    }
    let mut fields = vec![
        ("status", json_str(if code == 0 { "pass" } else { "fail" })),
        ("exit_code", code.to_string()),
    ];
    if let Some(r) = reason {
        fields.push(("reason", json_str(r)));
    }
    log.event("end", &fields);

    if let Err(e) = fs::write(&result_path, result_json(&report, code, reason)) {
        eprintln!(
            "error: cannot write result file `{}`: {e}. Pass --result with a writable path.",
            result_path.display()
        );
        return ExitCode::from(2);
    }
    ExitCode::from(code)
}

fn run(args: &[String], log: &mut Log, report: &mut Report) -> Result<(), Failure> {
    let opts = parse(args).map_err(|r| fail(2, r))?;

    let rec = match &opts.replay {
        Some(path) => {
            let text = fs::read_to_string(path).map_err(|e| {
                fail(
                    2,
                    format!(
                        "cannot read replay file `{}`: {e}. Check the path.",
                        path.display()
                    ),
                )
            })?;
            Replay::parse(&text)
                .map_err(|e| fail(2, format!("replay file `{}`: {e}", path.display())))?
        }
        None => Replay {
            seed: opts.seed.unwrap_or(0),
            frames: opts.frames.unwrap_or(600),
            checkpoint_every: opts
                .checkpoint_every
                .unwrap_or(replay::DEFAULT_CHECKPOINT_EVERY),
            inputs: Vec::new(),
            checkpoints: Vec::new(),
        },
    };
    let (content, world) = match &opts.scene {
        Some(path) => game::read_scene(path, rec.seed).map_err(|e| fail(2, e))?,
        None => (Content::Sample, noir_core::sample::world(rec.seed)),
    };
    let actions = content.actions();
    if let Some((f, a)) = rec
        .inputs
        .iter()
        .find(|(_, a)| !actions.contains(&a.as_str()))
    {
        return Err(fail(
            2,
            format!(
                "unknown action `{a}` on frame {f}. This game understands: {}.",
                game::list(actions)
            ),
        ));
    }

    if opts.headless
        && let Some((f, path)) = opts.screenshots.iter().find(|(f, _)| *f > rec.frames)
    {
        return Err(fail(
            2,
            format!(
                "screenshot `{}` is for frame {f}, but the run has only {} frames. \
                 Use a frame from 0 to {}, or raise `--frames`.",
                path.display(),
                rec.frames,
                rec.frames
            ),
        ));
    }

    report.seed = Some(rec.seed);
    log.event(
        "start",
        &[
            (
                "mode",
                json_str(if opts.headless { "headless" } else { "window" }),
            ),
            ("seed", rec.seed.to_string()),
            ("frames", rec.frames.to_string()),
            ("checkpoint_every", rec.checkpoint_every.to_string()),
            ("inputs", rec.inputs.len().to_string()),
            ("replay", json_str(&opt_path(&opts.replay))),
        ],
    );

    // Loaded up front so a bad sound file fails the run before it starts.
    let mut mixer = content.mixer().map_err(|e| fail(2, e))?;
    let (world, checkpoints, inputs) = if opts.headless && opts.control.is_none() {
        report.frames = Some(rec.frames);
        let (world, checkpoints) = headless(&content, world, &rec, &opts.screenshots, log, report)?;
        (world, checkpoints, rec.inputs.clone())
    } else {
        let listener = match opts.control {
            Some(addr) => {
                let l = control::bind(addr).map_err(|e| fail(2, e))?;
                let bound = l.local_addr().unwrap_or(addr);
                log.event("control", &[("addr", json_str(&bound.to_string()))]);
                Some(l)
            }
            None => None,
        };
        // A replay plays to its end; otherwise `--frames` is an optional
        // limit. A headless controlled game runs only when stepped.
        let limit = if opts.replay.is_some() {
            Some(rec.frames)
        } else {
            opts.frames
        };
        let game = Game::new(
            content,
            world,
            limit,
            &rec.inputs,
            rec.checkpoint_every,
            &rec.checkpoints,
            opts.headless,
        );
        let session = match listener {
            Some(l) if opts.headless => controlled(game, l),
            l => window::play(game, l).map_err(|e| fail(3, e))?,
        };
        let frames = session.world.frame();
        report.frames = Some(frames);
        for shot in session.shots {
            log.event(
                "screenshot",
                &[
                    ("frame", shot.frame.to_string()),
                    ("file", json_str(&shot.path.display().to_string())),
                    ("pixel_hash", hex(shot.pixel_hash)),
                ],
            );
            report.screenshots.push(shot);
        }
        if let Some(d) = session.divergence {
            report.checkpoints = d.checkpoints.clone();
            return Err(diverged(&d));
        }
        // Recorded inputs apply before live ones on the same frame; a stable
        // sort by frame keeps that order for the replay.
        let mut inputs: Vec<(u64, String)> = rec
            .inputs
            .iter()
            .filter(|(f, _)| *f < frames)
            .cloned()
            .chain(session.live_inputs)
            .collect();
        inputs.sort_by_key(|(f, _)| *f);
        (session.world, session.checkpoints, inputs)
    };

    for (f, h) in &checkpoints {
        log.event("checkpoint", &[("frame", f.to_string()), ("hash", hex(*h))]);
    }
    report.checkpoints = checkpoints.clone();
    report.final_hash = Some(world.state_hash());
    report.sounds = noir_core::audio::log(&world).to_vec();
    check_sounds(&mut mixer, &report.sounds, log);

    if let Some(path) = &opts.record {
        let out = Replay {
            frames: world.frame(),
            inputs,
            checkpoints,
            ..rec
        };
        fs::write(path, out.to_text()).map_err(|e| {
            fail(
                2,
                format!(
                    "cannot write recording `{}`: {e}. Check the folder exists and is writable.",
                    path.display()
                ),
            )
        })?;
        log.event(
            "recorded",
            &[("file", json_str(&path.display().to_string()))],
        );
    }

    if opts.dump {
        print!("{}", world.dump());
    }
    println!("hash {:016x}", world.state_hash());
    Ok(())
}

/// Logs each sound name the game asked for that the mixer doesn't have,
/// once, with the frame it was first asked for.
fn check_sounds(
    mixer: &mut noir_audio::Mixer,
    sounds: &[noir_core::audio::PlaySound],
    log: &mut Log,
) {
    let mut seen = std::collections::HashSet::new();
    for s in sounds {
        if !mixer.has(&s.sound) && seen.insert(&s.sound) {
            let reason = mixer.play(s).err().unwrap_or_default();
            log.event(
                "sound_error",
                &[
                    ("frame", s.frame.to_string()),
                    ("reason", json_str(&reason)),
                ],
            );
        }
    }
}

/// Runs without a window, saving any screenshots along the way.
fn headless(
    content: &Content,
    mut world: World,
    rec: &Replay,
    shots: &[(u64, PathBuf)],
    log: &mut Log,
    report: &mut Report,
) -> Result<(World, Vec<(u64, u64)>), Failure> {
    // The GPU opens on the first screenshot, so plain runs never need one.
    let mut offscreen = None;
    let mut error = None;
    let mut shoot = |world: &World| {
        for (_, path) in shots.iter().filter(|(f, _)| *f == world.frame()) {
            if error.is_some() {
                return;
            }
            let first = offscreen.is_none();
            match take_shot(&mut offscreen, content, world, path) {
                Ok(shot) => {
                    if first && let Some(o) = &offscreen {
                        log.event("gpu", &[("adapter", json_str(&o.gpu.adapter_name()))]);
                    }
                    log.event(
                        "screenshot",
                        &[
                            ("frame", shot.frame.to_string()),
                            ("file", json_str(&path.display().to_string())),
                            ("pixel_hash", hex(shot.pixel_hash)),
                        ],
                    );
                    report.screenshots.push(shot);
                }
                Err((code, reason)) => error = Some(fail(code, reason)),
            }
        }
    };
    shoot(&world);
    let outcome = replay::run_observed(
        &mut world,
        &content.schedule(),
        rec.frames,
        &rec.inputs,
        rec.checkpoint_every,
        &rec.checkpoints,
        &mut shoot,
    );
    if let Some(f) = error {
        return Err(f);
    }
    match outcome {
        Ok(checkpoints) => Ok((world, checkpoints)),
        Err(d) => {
            report.checkpoints = d.checkpoints.clone();
            Err(diverged(&d))
        }
    }
}

const STARTER_SCENE: &str = "noir-scene 1
# Edit this file while `noir run --scene .` is open: saving reloads it.
# Format and components: docs/api.md in the NoirEngine repository.
view 320 180
clear #101018

[ball]
Position x=160 y=90
Velocity x=70 y=45
Sprite w=6 h=6 color=#f2d16b

[floor]
Position x=160 y=176
Sprite w=320 h=8 color=#3c4a6b
";

/// `noir new NAME`: a folder with a starter scene. Never overwrites.
fn new_game(args: &[String]) -> ExitCode {
    let [name] = args else {
        eprintln!("error: `noir new` takes one folder name, e.g. `noir new pong`.\n\n{USAGE}");
        return ExitCode::from(2);
    };
    let dir = PathBuf::from(name);
    if dir.exists() {
        eprintln!(
            "error: `{name}` already exists. Pick a new name; noir new never overwrites files."
        );
        return ExitCode::from(2);
    }
    let made =
        fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join("main.scene"), STARTER_SCENE));
    if let Err(e) = made {
        eprintln!("error: cannot create `{name}`: {e}. Check the parent folder is writable.");
        return ExitCode::from(2);
    }
    println!(
        "created {}\nrun it:   noir run --scene {name}",
        dir.join("main.scene").display()
    );
    ExitCode::SUCCESS
}

/// Runs a headless game that only moves when a control client says so.
fn controlled(mut game: Game<'_>, listener: TcpListener) -> game::Session {
    let (tx, rx) = mpsc::channel::<control::Incoming>();
    control::serve(listener, move |inc| tx.send(inc).is_ok());
    while !game.done() {
        let Ok(inc) = rx.recv() else { break };
        let reply = game.handle(&inc.line);
        let _ = inc.reply.send(reply.to_string());
    }
    game.into_session()
}

fn diverged(d: &Divergence) -> Failure {
    fail(
        1,
        format!(
            "replay diverged at frame {}: expected hash {:016x}, got {:016x}. \
             The last matching checkpoint was frame {}, so something changed between \
             frames {} and {}. Check the inputs and any engine change since the recording.",
            d.frame, d.expected, d.actual, d.last_good_frame, d.last_good_frame, d.frame
        ),
    )
}

fn opt_path(p: &Option<PathBuf>) -> String {
    p.as_ref()
        .map_or(String::new(), |p| p.display().to_string())
}

fn parse(args: &[String]) -> Result<RunArgs, String> {
    let Some((cmd, rest)) = args.split_first() else {
        return Err("no command given. Try `noir run` or `noir run --headless`.".into());
    };
    if cmd != "run" {
        return Err(format!(
            "unknown command `{cmd}`. The only command so far is `run`."
        ));
    }
    let mut out = RunArgs::default();
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .ok_or_else(|| format!("`{arg}` needs a value, e.g. `{arg} 42`."))
        };
        let number = |v: &String| {
            v.parse::<u64>()
                .map_err(|_| format!("`{arg}` must be a non-negative integer, got `{v}`."))
        };
        match arg.as_str() {
            "--headless" => out.headless = true,
            "--dump" => out.dump = true,
            "--frames" => out.frames = Some(number(value()?)?),
            "--seed" => out.seed = Some(number(value()?)?),
            "--checkpoint-every" => {
                let n = number(value()?)?;
                if n == 0 {
                    return Err("`--checkpoint-every` must be at least 1.".into());
                }
                out.checkpoint_every = Some(n);
            }
            "--replay" => out.replay = Some(value()?.into()),
            "--record" => out.record = Some(value()?.into()),
            "--log" => out.log = Some(value()?.into()),
            "--result" => out.result = Some(value()?.into()),
            "--control" => out.control = Some(control::parse_addr(value()?)?),
            "--scene" => out.scene = Some(value()?.into()),
            "--screenshot" => {
                let v = value()?;
                // Split at the first colon so Windows paths like C:\shots\a.png work.
                let (frame, path) = v.split_once(':').ok_or_else(|| {
                    format!("`--screenshot` takes FRAME:PATH, e.g. `--screenshot 120:shot.png`, got `{v}`.")
                })?;
                let frame = frame.parse::<u64>().map_err(|_| {
                    format!("`--screenshot` frame must be a non-negative integer, got `{frame}`.")
                })?;
                if !path.to_ascii_lowercase().ends_with(".png") {
                    return Err(format!(
                        "`--screenshot` saves PNG files, so the path must end in `.png`, got `{path}`."
                    ));
                }
                out.screenshots.push((frame, path.into()));
            }
            other => {
                return Err(format!("unknown option `{other}`. See the options below."));
            }
        }
    }
    if out.control.is_some() && !out.screenshots.is_empty() {
        return Err(
            "`--screenshot` can't be combined with `--control`; send {\"cmd\":\"screenshot\"} instead."
                .into(),
        );
    }
    if out.control.is_some() && out.headless && out.frames.is_some() {
        return Err(
            "a headless `--control` game runs only when stepped, so `--frames` does nothing. \
             Remove `--frames` and send {\"cmd\":\"step\",\"frames\":N}."
                .into(),
        );
    }
    if !out.headless && !out.screenshots.is_empty() {
        return Err("`--screenshot` works only with `--headless`. Add `--headless`.".into());
    }
    if out.replay.is_some() {
        for (flag, set) in [
            ("--seed", out.seed.is_some()),
            ("--frames", out.frames.is_some()),
            ("--checkpoint-every", out.checkpoint_every.is_some()),
        ] {
            if set {
                return Err(format!(
                    "`{flag}` cannot be used with `--replay`; the replay file sets it. Remove `{flag}`."
                ));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<RunArgs, String> {
        parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn parses_full_command() {
        assert_eq!(
            p("run --headless --frames 600 --seed 42 --dump --checkpoint-every 30 --record r.txt"),
            Ok(RunArgs {
                headless: true,
                frames: Some(600),
                seed: Some(42),
                checkpoint_every: Some(30),
                record: Some("r.txt".into()),
                dump: true,
                ..Default::default()
            })
        );
    }

    #[test]
    fn rejects_bad_input_with_a_fix() {
        let err = |s| p(s).unwrap_err();
        assert!(err("").contains("noir run"));
        assert!(err("run --headless --frames").contains("needs a value"));
        assert!(err("run --headless --seed -1").contains("non-negative"));
        assert!(err("run --headless --fast").contains("unknown option"));
        assert!(err("build").contains("unknown command"));
        assert!(err("run --headless --checkpoint-every 0").contains("at least 1"));
        assert!(err("run --headless --replay r.txt --seed 1").contains("Remove `--seed`"));
    }

    #[test]
    fn window_mode_is_the_default() {
        assert_eq!(
            p("run --seed 3"),
            Ok(RunArgs {
                seed: Some(3),
                ..Default::default()
            })
        );
    }

    #[test]
    fn parses_screenshots() {
        let got =
            p(r"run --headless --screenshot 0:a.png --screenshot 120:C:\shots\b.PNG").unwrap();
        assert_eq!(
            got.screenshots,
            vec![(0, "a.png".into()), (120, r"C:\shots\b.PNG".into())]
        );
        let err = |s| p(s).unwrap_err();
        assert!(err("run --headless --screenshot a.png").contains("FRAME:PATH"));
        assert!(err("run --headless --screenshot x:a.png").contains("non-negative"));
        assert!(err("run --headless --screenshot 1:a.jpg").contains(".png"));
        assert!(err("run --screenshot 1:a.png").contains("only with `--headless`"));
    }

    #[test]
    fn icon_decodes_to_96px_rgba() {
        let (w, h, rgba) = noir_render::decode_png(ICON_PNG).unwrap();
        assert_eq!((w, h, rgba.len()), (96, 96, 96 * 96 * 4));
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(json_str("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
    }
}
