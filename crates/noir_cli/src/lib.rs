//! `noir`: the NoirEngine command-line toolchain, as a library.
//!
//! Every run is made for machines first: it never prompts, logs JSON lines,
//! records the seed and writes a result file, pass or fail.
//!
//! A game is a small crate whose `main` hands its systems and components to
//! [`GameDef`] and calls [`GameDef::run`]. The game's binary then takes every
//! `noir` command (`run`, `exam`, `mcp`) with its own logic built in.

#![deny(missing_docs)]

use std::fs;
use std::io::Write;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{OnceLock, mpsc};

pub mod alloc;
mod control;
mod debug;
mod exam;
mod exam_checks;
mod exam_plan;
mod game;
mod goals;
mod mcp;
mod online;
mod projects;
mod script;
mod window;

/// The text of a file in the running scene's folder, by its path there
/// (`levels/two.scene`). Game code uses it to pick levels and prefabs while
/// it runs; web and Android exports build `.scene` and `.txt` files in, and
/// the same call reads them there.
pub fn read_file(path: &str) -> Result<String, String> {
    noir_core::scene::inside_folder(path)?;
    let dir = game::SCENE_DIR
        .lock()
        .ok()
        .and_then(|d| d.clone())
        .ok_or("no scene is loaded yet, so there's no game folder to read from.")?;
    std::fs::read_to_string(dir.join(path)).map_err(|e| format!("cannot read `{path}`: {e}."))
}

use game::{Content, Game, SHOT_SIZE, Shot, take_shot};
use noir_core::replay::{self, Divergence, Replay};
use noir_core::scene::{Registry, SceneComponent};
use noir_core::{System, World};
use noir_physics::saved::Store;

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
       noir new NAME [--noira]
       noir check [GAME] [--speed]
       noir test [GAME]
       noir fix [GAME]
       noir export GAME [--web | --android] [--out DIR]
       noir projects
       noir licenses
       noir mcp
       noir exam [--only PREFIX]

Commands:
  run    Run a scene file, or the built-in bouncing-boxes sample
  new    Create a game folder NAME with a starter main.scene and code in
         Rust, or with rules in Noira (--noira), which need no Rust build
  check  List the mistakes in GAME, a game folder or its rules in Noira, without
         playing it (default: this folder). --speed also says how each loop
         over things runs. The exit code is 0 when there are none, else 2
  test   Play every replay in GAME and GAME/tests, and say which ones reach
         their goals (default: this folder)
  fix    Bring the rules in Noira of GAME (default: this folder) up to date when
         they are for an older version, and say what changed
  export Build GAME (a game folder) in release mode and copy what a player
         needs into DIR (default GAME/dist): the executable, its .scene
         files and its sounds/, images/, fonts/, levels/ and models/
  projects
         Open a window with your games, to make, import, run and remove them
         (Windows only so far)
  licenses
         Print the licenses of the libraries that NoirEngine and exported games
         contain. An export has them in engine-licenses.txt
  mcp    Serve MCP over stdio so an AI agent can launch and drive games
  exam   Score the engine against a fixed list of checks (see noir exam --help)

Options for run:
  --scene FILE            Play a text scene (a folder means FILE/main.scene).
                          In a window, saving the file reloads it.
  --headless              Run without a window. Without it, a window opens:
                          R reverses, S spawns, D despawns, Esc quits.
  --frames N              Fixed 60 Hz steps to run, counted from where a saved
                          game left off (headless default 600;
                          in a window, close after N frames, else run until closed)
  --seed S                RNG seed, a non-negative integer (default 0)
  --checkpoint-every N    Take a state hash every N frames (default 60; in a
                          window only with this, --record or --replay)
  --replay FILE           Feed inputs from FILE and check its checkpoints.
                          Seed, frames and checkpoint spacing come from FILE.
  --record FILE           Save seed, inputs and checkpoints to FILE
                          (in a window, the keys you pressed)
  --goal GOAL             Something that has to be true at the end, or the run
                          fails: `score.Counter.value >= 5`, `plate.finished`,
                          `count(all Enemy) == 0`. Repeatable, and `--record`
                          writes it into the replay
  --saved FILE            Where things with `Saved` are kept between runs: read
                          at the start, written at the end (default in a window:
                          saved.txt beside the scene; headless: nowhere)
  --screenshot FRAME:PATH Headless only, repeatable: save a 640x360 PNG of the
                          state at FRAME (0 is a new game's starting state)
  --control ADDR          Accept JSON commands on ADDR, a loopback address such
                          as 127.0.0.1:7777 (port 0 picks a free one; the
                          address is logged). Headless, the game then runs
                          only when told to `step`.
  --host PORT             Play a two-player game with another computer: wait
                          for it on PORT (7878 is usual), then start
  --join ADDRESS          Play with the computer that hosts at ADDRESS, such as
                          192.168.1.20 or 192.168.1.20:7878
  --dump                  Print the final world state as text
  --profile               Time every system: prints a table, slowest first, and
                          adds it to the result JSON
  --debug                 Start with the debug view: outlines of colliders,
                          names and numbers, in the window (F3 there opens and
                          closes it) and in screenshots
  --log FILE              Write JSON log lines to FILE instead of stderr
  --result FILE           Where to write the result JSON (default noir-result.json)
  -h, --help              Show this help
  -V, --version           Show the version

Exit codes: 0 pass, 1 replay or online game diverged or a goal wasn't reached, 2 bad usage, bad input
file or no connection to the other player,
3 no window or GPU available.";

const DEFAULT_RESULT: &str = "noir-result.json";

#[derive(Debug, Default, PartialEq)]
struct RunArgs {
    headless: bool,
    frames: Option<u64>,
    seed: Option<u64>,
    checkpoint_every: Option<u64>,
    replay: Option<PathBuf>,
    goals: Vec<String>,
    record: Option<PathBuf>,
    dump: bool,
    profile: bool,
    debug: bool,
    log: Option<PathBuf>,
    result: Option<PathBuf>,
    screenshots: Vec<(u64, PathBuf)>,
    control: Option<SocketAddr>,
    scene: Option<PathBuf>,
    host: Option<u16>,
    join: Option<String>,
    saved: Option<PathBuf>,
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
    /// Whether the command itself was wrong, so that all of them help.
    bad_command: bool,
    seed: Option<u64>,
    frames: Option<u64>,
    final_hash: Option<u64>,
    checkpoints: Vec<(u64, u64)>,
    screenshots: Vec<Shot>,
    sounds: Vec<noir_core::audio::PlaySound>,
    profile: Option<noir_core::Profile>,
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
                "{{\"frame\":{},\"sound\":{},\"volume\":{},\"pan\":{},{}\"bus\":\"{}\"}}",
                s.frame,
                json_str(&s.sound),
                s.volume,
                s.pan,
                match s.pitch {
                    1.0 => String::new(),
                    pitch => format!("\"pitch\":{pitch},"),
                },
                s.bus.name()
            )
        })
        .collect();
    format!(
        "{{\"status\":{},\"exit_code\":{code},\"reason\":{},\"seed\":{},\"frames\":{},\"final_hash\":{},\"checkpoints\":[{}],\"screenshots\":[{}],\"sounds\":[{}]{}}}\n",
        json_str(if code == 0 { "pass" } else { "fail" }),
        reason.map_or("null".into(), json_str),
        json_opt(report.seed),
        json_opt(report.frames),
        report.final_hash.map_or("null".into(), hex),
        checkpoints.join(","),
        shots.join(","),
        sounds.join(","),
        report.profile.as_ref().map_or(String::new(), |p| format!(
            ",\"profile\":{}",
            game::profile_json(p)
        ))
    )
}

/// Value after `flag`, read before full parsing so even a usage error still
/// reaches the right log and result file.
fn early_value(args: &[String], flag: &str) -> Option<PathBuf> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(PathBuf::from)
}

/// What a game crate adds to the engine. Build one in `main` and call
/// [`GameDef::run`]:
///
/// ```no_run
/// fn serve(world: &mut noir_core::World) { /* game rules */ }
///
/// fn main() -> std::process::ExitCode {
///     noir_cli::GameDef::new()
///         .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
///         .system("serve", serve)
///         .run()
/// }
/// ```
#[derive(Default)]
pub struct GameDef {
    pub(crate) scene: Option<PathBuf>,
    pub(crate) systems: Vec<(&'static str, System)>,
    pub(crate) late_systems: Vec<(&'static str, System)>,
    pub(crate) components: Vec<fn(&mut Registry)>,
    /// Started without a command, as a player does.
    pub(crate) for_players: bool,
}

static GAME: OnceLock<GameDef> = OnceLock::new();

/// The running game's additions; empty for the plain `noir` tool.
pub(crate) fn game_def() -> &'static GameDef {
    // Not in GAME, which tells this program from a game's own.
    static NONE: OnceLock<GameDef> = OnceLock::new();
    GAME.get()
        .unwrap_or_else(|| NONE.get_or_init(GameDef::default))
}

impl GameDef {
    /// A game with no additions yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The scene `noir run` plays when no `--scene` is given.
    pub fn scene(mut self, path: impl Into<PathBuf>) -> Self {
        self.scene = Some(path.into());
        self
    }

    /// A system that runs every frame after input and before movement and
    /// physics, in the order added. It sees last frame's contacts.
    pub fn system(mut self, name: &'static str, system: System) -> Self {
        self.systems.push((name, system));
        self
    }

    /// A system that runs after physics, so it sees this frame's contacts.
    pub fn late_system(mut self, name: &'static str, system: System) -> Self {
        self.late_systems.push((name, system));
        self
    }

    /// A component scene files may use.
    pub fn component<T: SceneComponent>(mut self) -> Self {
        self.components.push(|r: &mut Registry| {
            r.register::<T>();
        });
        self
    }

    /// Runs the `noir` command line with this game built in. With no
    /// arguments (a double-click) it plays the game in a window.
    pub fn run(mut self) -> ExitCode {
        // A main.scene next to the executable wins, so the game folder can
        // be copied anywhere.
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("main.scene")))
            .filter(|p| p.is_file());
        if beside.is_some() {
            self.scene = beside;
        }
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        self.for_players = args.is_empty();
        if GAME.set(self).is_err() {
            eprintln!("error: GameDef::run was called twice.");
            return ExitCode::from(2);
        }
        if args.is_empty() {
            hide_own_console();
            let result = std::env::temp_dir().join("noir-game-result.json");
            args = vec![
                "run".into(),
                "--result".into(),
                result.display().to_string(),
            ];
        }
        main_with(args)
    }
}

/// Closes the console window Windows opens for a double-clicked game. A
/// console the game was started from (PowerShell, cmd) is left alone.
fn hide_own_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
            fn FreeConsole() -> i32;
        }
        let mut ids = [0u32; 4];
        // SAFETY: plain Win32 calls; `ids` outlives the call and its length is passed.
        unsafe {
            if GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 {
                FreeConsole();
            }
        }
    }
}

/// The `noir` command line. Game crates call [`GameDef::run`] instead. In an
/// exported game without Rust code, this is the game.
pub fn main() -> ExitCode {
    let exe = std::env::current_exe().ok();
    let rules = exe.and_then(|exe| Some(exe.parent()?.join(noir_rules::PACKED)));
    let Some(rules) = rules.filter(|f| f.is_file()) else {
        let args: Vec<String> = std::env::args().skip(1).collect();
        // Here and not in `main_with`, because games have no project manager.
        return match args.first().is_some_and(|a| a == "projects") {
            true => projects::main(&args[1..]),
            false => main_with(args),
        };
    };
    let played = fs::read(&rules)
        .map_err(|e| format!("cannot read it: {e}."))
        .and_then(|bytes| noir_rules::play_packed(bytes, full_registry));
    if let Err(e) = played {
        eprintln!("error: `{}`: {e}", rules.display());
        return ExitCode::from(2);
    }
    GameDef::new().run()
}

fn main_with(args: Vec<String>) -> ExitCode {
    // An exported game is for players. It plays, also in a test, and does nothing else.
    if is_exported() {
        let not_a_game = |a: &String| a == "--control" || a == "--record";
        if args.first().is_some_and(|a| a != "run") || args.iter().any(not_a_game) {
            eprintln!(
                "error: this is a finished game. Start it without anything behind its name. `run --headless --frames 60` plays it without a window."
            );
            return ExitCode::from(2);
        }
    }
    match args.first().map(String::as_str) {
        Some("mcp") => return mcp::serve(),
        Some("exam") => return exam::main(&args[1..]),
        Some("new") => return new_game(&args[1..]),
        Some("export") => return export_game(&args[1..]),
        Some("check") => return check_game(&args[1..]),
        Some("test") => return test_game(&args[1..]),
        Some("fix") => return fix_game(&args[1..]),
        Some("licenses") => {
            // Whoever reads it may close the pipe early, as `head` does.
            let _ = std::io::Write::write_all(&mut std::io::stdout(), LICENSES.as_bytes());
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if let [a] = &args[..]
        && (a == "-V" || a == "--version")
    {
        println!("noir {}", version());
        return ExitCode::SUCCESS;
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
        if report.bad_command {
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
    let opts = parse(args).map_err(|r| {
        report.bad_command = true;
        fail(2, r)
    })?;

    if let Some(path) = &opts.record {
        check_writable(path)?;
    }
    // The guest needs the host's seed before it can load the game.
    let mut peer = match &opts.join {
        Some(a) => {
            let addrs = online::parse_join(a).map_err(|e| fail(2, e))?;
            log.event("joining", &[("addr", json_str(a))]);
            Some(online::join(&addrs).map_err(|e| fail(2, e))?)
        }
        None => None,
    };
    let mut rec = match &opts.replay {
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
            seed: peer.as_ref().map_or(opts.seed.unwrap_or(0), |p| p.seed),
            frames: opts.frames.unwrap_or(600),
            checkpoint_every: opts
                .checkpoint_every
                .unwrap_or(replay::DEFAULT_CHECKPOINT_EVERY),
            inputs: Vec::new(),
            steps: Vec::new(),
            checkpoints: Vec::new(),
            saved: Vec::new(),
            goals: Vec::new(),
        },
    };
    rec.goals.extend(opts.goals.iter().cloned());
    let goals = goals::parse(&rec.goals).map_err(|e| fail(2, e))?;
    let scene = opts.scene.as_ref().or(game_def().scene.as_ref());
    script::settle(&mut rec, scene.map(PathBuf::as_path)).map_err(|e| fail(e.0, e.1))?;
    let (content, mut world) = match scene {
        Some(path) => game::read_scene(path, rec.seed).map_err(|e| fail(2, e))?,
        // Benchmark hook: `NOIR_BENCH_BOXES=N` starts the sample with N boxes.
        None => match std::env::var("NOIR_BENCH_BOXES")
            .ok()
            .and_then(|n| n.parse().ok())
        {
            Some(n) => (Content::Sample, noir_core::sample::world_with(rec.seed, n)),
            None => (Content::Sample, noir_core::sample::world(rec.seed)),
        },
    };
    if !goals.is_empty() {
        let registry = game::registry_of(&world);
        let checked = goals.iter().try_for_each(|g| g.check_names(&registry));
        checked.map_err(|e| fail(2, e))?;
    }
    let saved_file = match opts.replay {
        // It has its own.
        Some(_) => {
            let store = Store::read(rec.saved.iter().map(String::as_str))
                .map_err(|e| fail(2, format!("the replay's `saved` line is wrong: {e}")))?;
            world.insert_resource(store);
            None
        }
        // Two computers could have kept different things, and then their games would drift apart.
        None if peer.is_some() || opts.host.is_some() => None,
        None => opts
            .saved
            .clone()
            .or_else(|| content.saved_file().filter(|_| !opts.headless)),
    };
    if let Some(file) = &saved_file {
        // A saved game has its own, too.
        if world.resource::<Store>().is_none() {
            // A file that someone named may be anything, so that one stays where it is.
            let store = game::read_saved(file, opts.saved.is_none());
            world.insert_resource(store.map_err(|e| fail(2, e))?);
        }
        rec.saved = saved_lines(&world);
    }
    if let Some((f, a)) = rec.inputs.iter().find(|(_, a)| !content.accepts(a)) {
        return Err(fail(
            2,
            format!(
                "unknown action `{a}` on frame {f}. This game understands: {}.",
                game::list(&content.actions())
            ),
        ));
    }

    // A saved game starts at its own frame. Replays, screenshots and results name
    // frames counted from the game's start, so only `--frames` is moved (CORE-3).
    let start = world.frame();
    if opts.replay.is_none() {
        rec.frames = start.saturating_add(rec.frames);
    } else if rec.frames < start {
        return Err(fail(
            2,
            format!(
                "the replay ends at frame {}, but this saved game starts at frame {start}. \
                 Use the scene or save the replay was recorded from.",
                rec.frames
            ),
        ));
    }
    if opts.headless
        && let Some((f, path)) = opts
            .screenshots
            .iter()
            .find(|(f, _)| !(start..=rec.frames).contains(f))
    {
        return Err(fail(
            2,
            format!(
                "screenshot `{}` is for frame {f}, but the run has only {} frames. \
                 Use a frame from {start} to {}, or raise `--frames`.",
                path.display(),
                rec.frames - start,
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

    for doubt in content.doubts() {
        log.event("warning", &[("reason", json_str(doubt))]);
    }

    // Loaded up front so a bad sound file fails the run before it starts.
    let mut mixer = content.mixer().map_err(|e| fail(2, e))?;
    if let Some(port) = opts.host {
        online::for_two(&content.actions()).map_err(|e| fail(2, e))?;
        let listener = online::listen(port).map_err(|e| fail(2, e))?;
        let port = listener.local_addr().map_or(port, |a| a.port());
        let ip = online::local_ip().unwrap_or_else(|| "127.0.0.1".into());
        log.event("hosting", &[("join", json_str(&format!("{ip}:{port}")))]);
        let dropped = |why: &str| log.event("caller_dropped", &[("reason", json_str(why))]);
        peer = Some(online::host(&listener, rec.seed, dropped).map_err(|e| fail(2, e))?);
    }
    let with = match peer {
        Some(p) => {
            let o = p
                .start(&world, &content.actions())
                .map_err(|e| fail(2, e))?;
            let (player, delay) = (o.player.to_string(), o.delay().to_string());
            log.event("online", &[("player", player), ("delay_frames", delay)]);
            Some(o)
        }
        None => None,
    };
    // A window waits for an edit that fixes the mistake, unless it was told when to end. The frames
    // stand still by then, so it would never get there.
    if opts.headless || opts.frames.is_some() || opts.replay.is_some() {
        noir_rules::quit_on_error(&mut world);
    }
    let keep = |world: &World| match &saved_file {
        Some(file) => game::write_saved(file, world).map_err(|e| fail(2, e)),
        None => Ok(()),
    };
    // What the player had before the mistake counts.
    let rules_failed = |world: &World| {
        noir_rules::error(world).map(|e| keep(world).err().unwrap_or_else(|| fail(2, e)))
    };
    let (world, checkpoints, inputs) = if opts.headless && opts.control.is_none() && with.is_none()
    {
        report.frames = Some(rec.frames);
        let (world, checkpoints) = headless(&content, world, &rec, &opts, log, report)?;
        let end = world.frame();
        report.frames = Some(end);
        if let Some(f) = rules_failed(&world) {
            return Err(f);
        }
        // A game that quits early must not pass checks it never got to.
        if let Some((f, _)) = rec.checkpoints.iter().find(|(f, _)| *f > end) {
            report.checkpoints = checkpoints;
            return Err(fail(
                1,
                format!(
                    "the game quit at frame {end}, before the replay's checkpoint at frame {f}."
                ),
            ));
        }
        if let Some((f, path)) = opts.screenshots.iter().find(|(f, _)| *f > end) {
            return Err(fail(
                2,
                format!(
                    "the game quit at frame {end}, so there is no screenshot `{}` of frame {f}.",
                    path.display()
                ),
            ));
        }
        let mut inputs = rec.inputs.clone();
        inputs.retain(|(f, _)| *f < end);
        (world, checkpoints, inputs)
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
        let limit = if opts.replay.is_some() || (opts.headless && with.is_some()) {
            Some(rec.frames)
        } else {
            opts.frames.map(|_| rec.frames)
        };
        // Hashing a world with 100,000 things takes about as long as six frames, which would be a
        // stutter in every second. So a window only does it for something that needs it.
        let hashes = opts.headless
            || opts.control.is_some()
            || opts.record.is_some()
            || opts.replay.is_some()
            || opts.checkpoint_every.is_some()
            || with.is_some();
        let mut game = Game::new(
            content,
            world,
            limit,
            &rec.inputs,
            if hashes { rec.checkpoint_every } else { 0 },
            &rec.checkpoints,
            opts.headless && with.is_none(),
        );
        if let Some(o) = with {
            game.play_online(o);
        }
        game.saved_file = saved_file.clone();
        if opts.profile {
            game.measure();
        }
        game.debug = opts.debug.then(Default::default);
        let session = match listener {
            Some(l) if opts.headless => controlled(game, l),
            None if opts.headless => unattended(game),
            l => window::play(game, l).map_err(|e| fail(3, e))?,
        };
        let frames = session.world.frame();
        report.frames = Some(frames);
        report.profile = session.profile.filter(|_| opts.profile);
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
        match session.link {
            Some(online::Link::Left) => log.event("player_left", &[("frame", frames.to_string())]),
            Some(online::Link::Drifted(f)) => {
                report.checkpoints = session.checkpoints;
                return Err(fail(
                    1,
                    format!(
                        "the two computers' games no longer matched at frame {f}. Both need the same \
                         build. If they have it, game code used something that differs between \
                         computers, such as the clock or the order of a HashMap."
                    ),
                ));
            }
            _ => {}
        }
        if let Some(f) = rules_failed(&session.world) {
            return Err(f);
        }
        if session.edited && opts.record.is_some() {
            return Err(fail(
                2,
                "nothing was recorded: the game's files changed while it ran, so a recording couldn't play it again. Record a run without edits.",
            ));
        }
        if let Some(d) = session.divergence {
            report.checkpoints = d.checkpoints.clone();
            return Err(diverged(&d));
        }
        // Recorded inputs apply before live ones on the same frame; a stable
        // sort by frame keeps that order for the replay.
        // After a reload the replay's inputs belonged to the old world.
        let replayed = if session.reloaded {
            &[][..]
        } else {
            &rec.inputs[..]
        };
        let mut inputs: Vec<(u64, String)> = replayed
            .iter()
            .filter(|(f, _)| *f < frames)
            .cloned()
            .chain(session.live_inputs)
            .collect();
        inputs.sort_by_key(|(f, _)| *f);
        if session.reloaded {
            rec.saved = session.saved;
        }
        (session.world, session.checkpoints, inputs)
    };

    keep(&world)?;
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

    // A reader that stops early, such as `head`, must not stop the result file (TOOLS-8).
    let mut out = std::io::stdout().lock();
    if opts.dump {
        let _ = out.write_all(world.dump().as_bytes());
    }
    let _ = writeln!(out, "hash {:016x}", world.state_hash());
    if let Some(p) = &report.profile {
        let _ = write!(out, "{}", profile_table(p));
    }
    if goals.is_empty() {
        return Ok(());
    }
    let missed = goals::missed(&goals, &world, &game::registry_of(&world));
    log.event(
        "goals",
        &[
            ("asked", goals.len().to_string()),
            ("reached", missed.is_none().to_string()),
        ],
    );
    missed.map_or(Ok(()), |m| Err(fail(1, m)))
}

/// What the world keeps for the next run, as a replay has it.
fn saved_lines(world: &World) -> Vec<String> {
    world.resource::<Store>().map_or(Vec::new(), Store::lines)
}

/// `--profile`'s table: every system, slowest first.
fn profile_table(p: &noir_core::Profile) -> String {
    let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
    let frames = p.frames.max(1) as f64;
    let mut systems: Vec<_> = p.systems.iter().collect();
    systems.sort_by_key(|t| std::cmp::Reverse(t.total));
    let all: std::time::Duration = systems.iter().map(|t| t.total).sum();
    let mut out = format!(
        "{} frames, {:.3} ms each in systems (60 a second leaves 16.7 ms)\n{:<16} {:>9} {:>6} {:>9}  at frame\n",
        p.frames,
        ms(all) / frames,
        "system",
        "avg ms",
        "share",
        "worst ms"
    );
    for t in systems {
        let share = 100.0 * t.total.as_secs_f64() / all.as_secs_f64().max(1e-12);
        out += &format!(
            "{:<16} {:>9.3} {share:>5.0}% {:>9.3}  {}\n",
            t.name,
            ms(t.total) / frames,
            ms(t.worst),
            t.worst_frame
        );
    }
    out
}

/// Checks that a file can be written at `path` before a long run, without
/// touching one that is there (TOOLS-19).
fn check_writable(path: &Path) -> Result<(), Failure> {
    let open = |new: bool| {
        fs::OpenOptions::new()
            .write(true)
            .create_new(new)
            .open(path)
            .map(|_| ())
    };
    let ok = if path.exists() {
        open(false)
    } else {
        open(true).and_then(|()| fs::remove_file(path))
    };
    ok.map_err(|e| {
        fail(
            2,
            format!(
                "cannot write recording `{}`: {e}. Check the folder exists and is writable.",
                path.display()
            ),
        )
    })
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
        if !s.sound.is_empty() && !mixer.has(&s.sound) && seen.insert(&s.sound) {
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
    opts: &RunArgs,
    log: &mut Log,
    report: &mut Report,
) -> Result<(World, Vec<(u64, u64)>), Failure> {
    // The GPU opens on the first screenshot, so plain runs never need one.
    let mut offscreen = None;
    let mut error = None;
    let mut shoot = |world: &World| {
        for (_, path) in opts.screenshots.iter().filter(|(f, _)| *f == world.frame()) {
            if error.is_some() {
                return;
            }
            let first = offscreen.is_none();
            match take_shot(&mut offscreen, content, world, path, opts.debug) {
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
    let frames = rec.frames - world.frame();
    let mut schedule = content.schedule();
    if opts.profile {
        schedule.measure();
    }
    let outcome = replay::run_observed(
        &mut world,
        &schedule,
        frames,
        &rec.inputs,
        rec.checkpoint_every,
        &rec.checkpoints,
        &mut shoot,
    );
    if let Some(f) = error {
        return Err(f);
    }
    report.profile = schedule.profile();
    match outcome {
        Ok(checkpoints) => Ok((world, checkpoints)),
        Err(d) => {
            report.checkpoints = d.checkpoints.clone();
            Err(diverged(&d))
        }
    }
}

const STARTER_SCENE: &str = "noir-scene 1
# Edit this file while the game is open: saving reloads it.
# Format and components: docs/api.md in the NoirEngine repository.
view 320 180
clear #101018
bind jump Space

[ball]
Position x=160 y=90
Velocity x=70 y=45
Sprite w=6 h=6 color=#f2d16b

[floor]
Position x=160 y=176
Sprite w=320 h=8 color=#3c4a6b
";

const STARTER_MAIN: &str = r#"//! NAME: a NoirEngine game.
//!
//! `cargo run --release -- run` plays it in a window. Every noir command
//! works on this binary too: `-- run --headless`, `-- exam`, `-- mcp`.

use noir_core::prelude::*;

scene_component! {
    /// Counts jumps. Scene files can use it: `Jumps count=0`.
    struct Jumps { count: u32 = 0 }
}

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Jumps>()
        .system("hello", hello)
        .run()
}

/// Plays a blip each time `jump` (Space) is pressed.
fn hello(world: &mut World) {
    if world.resource::<Input>().is_some_and(|i| i.pressed("jump")) {
        play(world, "blip", 0.5, 0.0);
    }
}
"#;

const STARTER_RULES: &str = r#"# NAME: a NoirEngine game.
# `noi run` in this folder plays it in a window, and so does
# `noir run --scene NAME` in the folder above. Edit this file while the game is
# open: saving reloads it. The language: docs/noira.md in the NoirEngine
# repository.

on tick
  # The ball bounces off the sides, the top and the floor.
  if ball.x < 3
    ball.vx = abs(ball.vx)
  if ball.x > 317
    ball.vx = -abs(ball.vx)
  if ball.y < 3
    ball.vy = abs(ball.vy)
  if ball.y > 169
    ball.vy = -abs(ball.vy)

  # `jump` is Space, as main.scene says.
  if pressed("jump")
    ball.vy = -120
    play("blip", 0.5)
"#;

/// The engine's `crates` folder, without `..` in its path when it can be.
fn engine_crates() -> PathBuf {
    let baked = Path::new(env!("CARGO_MANIFEST_DIR"));
    match baked.ancestors().nth(2) {
        Some(root) if is_engine(root) => root.join("crates"),
        _ => engine_root().join("crates"),
    }
}

/// The engine's version, which is the newest one in the changelog, and the
/// commit this was built from.
fn version() -> String {
    let newest = include_str!("../../../CHANGELOG.md")
        .lines()
        .find_map(|l| l.strip_prefix("## v"))
        .unwrap_or("unknown");
    match env!("NOIR_BUILD_COMMIT") {
        "" => newest.into(),
        commit => format!("{newest} ({commit})"),
    }
}

/// Added to `noir_cli` in the Cargo.toml of a new game: a `noir` built without
/// sound and gamepads makes games that build without their packages too.
const NO_DEFAULTS: &str = if cfg!(all(feature = "sound", feature = "gamepad")) {
    ""
} else {
    ", default-features = false"
};

/// Cargo.toml for a new game in `dir`. Inside the engine's `games` folder
/// the game joins the engine workspace and uses relative paths; anywhere
/// else it is its own workspace and points at this engine checkout.
fn starter_manifest(name: &str, dir: &std::path::Path) -> String {
    let crates = engine_crates();
    let games = crates.parent().map(|e| e.join("games"));
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    let in_engine = match (fs::canonicalize(parent), games.map(fs::canonicalize)) {
        (Ok(p), Some(Ok(g))) => p == g,
        _ => false,
    };
    let at = |krate: &str| {
        if in_engine {
            format!("../../crates/{krate}")
        } else {
            // shortcut: absolute path to this checkout; switch to a git or crates.io dependency once the engine is published.
            crates.join(krate).display().to_string().replace('\\', "/")
        }
    };
    let mut toml = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nnoir_cli = {{ path = \"{}\"{} }}\nnoir_core = {{ path = \"{}\" }}\nnoir_physics = {{ path = \"{}\" }}\n",
        at("noir_cli"),
        NO_DEFAULTS,
        at("noir_core"),
        at("noir_physics")
    );
    if !in_engine {
        toml += "\n# A game is its own workspace.\n[workspace]\n";
    }
    toml
}

/// The scene of a game that was named by its folder, or by its rules.
fn scene_of(game: &Path) -> PathBuf {
    let mut names = noir_rules::OLDER_FILES.iter().chain([&noir_rules::FILE]);
    match names.any(|name| game.file_name().is_some_and(|f| *f == **name)) {
        true => game.with_file_name("main.scene"),
        false => game.to_path_buf(),
    }
}

/// `noir fix [GAME]`: brings the rules of a game up to date, and then checks
/// them as `noir check` does.
fn fix_game(args: &[String]) -> ExitCode {
    if args.len() > 1 || args.iter().any(|a| a.starts_with('-')) {
        eprintln!("error: `noir fix` takes one game folder.\n\n{USAGE}");
        return ExitCode::from(2);
    }
    let game = PathBuf::from(args.first().map_or(".", |g| g.as_str()));
    let scene = scene_of(&game);
    let left = game::fix(&scene).and_then(|said| {
        print!("{said}");
        game::read_scene(&scene, 0)
    });
    match left {
        Ok(_) => {
            println!("{}: ok", game.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

/// `noir check [GAME] [--speed]`: loads the game as `noir run` does, and stops
/// before its first frame.
fn check_game(args: &[String]) -> ExitCode {
    let (options, games): (Vec<_>, Vec<_>) = args.iter().partition(|a| a.starts_with('-'));
    if games.len() > 1 || options.len() > 1 || options.iter().any(|o| *o != "--speed") {
        eprintln!("error: `noir check` takes one game folder, and `--speed`.\n\n{USAGE}");
        return ExitCode::from(2);
    }
    let game = PathBuf::from(games.first().map_or(".", |g| g.as_str()));
    let scene = scene_of(&game);
    let speed = |world: World| match options.is_empty() {
        true => Ok(String::new()),
        false => noir_rules::speed(&world),
    };
    let checked = game::read_scene(&scene, 0).and_then(|(content, world)| {
        let doubts = [content.doubts(), &game::wrong_models(&world, &scene)].concat();
        match doubts.is_empty() {
            true => speed(world),
            false => Err(doubts.join("\n")),
        }
    });
    match checked {
        Ok(said) => {
            print!("{said}");
            println!("{}: ok", game.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

/// `noir test [GAME]`: plays the game's replays, as fast as they go.
fn test_game(args: &[String]) -> ExitCode {
    if args.len() > 1 || args.iter().any(|a| a.starts_with('-')) {
        eprintln!("error: `noir test` takes one game folder.\n\n{USAGE}");
        return ExitCode::from(2);
    }
    let game = PathBuf::from(args.first().map_or(".", |g| g.as_str()));
    let scene = scene_of(&game);
    let folder = match scene.is_dir() {
        true => scene.clone(),
        false => scene.parent().map_or(".".into(), PathBuf::from),
    };
    let mut replays = Vec::new();
    for dir in [folder.clone(), folder.join("tests")] {
        let files = fs::read_dir(dir).into_iter().flatten().flatten();
        let files = files.map(|f| f.path());
        replays.extend(files.filter(|f| f.extension().is_some_and(|e| e == "replay")));
    }
    replays.sort();
    if replays.is_empty() {
        eprintln!(
            "error: there are no replays in `{0}` or its `tests` folder. Record one while you play: `noir run --scene {0} --record {1} --goal \"score.Counter.value >= 5\"`.",
            folder.display(),
            folder.join("tests").join("win.replay").display()
        );
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for file in &replays {
        match test_replay(&scene, file) {
            Ok(said) => println!("{}: ok, {said}", file.display()),
            Err(why) => {
                failed += 1;
                println!("{}: failed. {why}", file.display());
            }
        }
    }
    println!("{} of {} passed", replays.len() - failed, replays.len());
    ExitCode::from(u8::from(failed > 0))
}

/// Plays one replay to its end. A game that was edited since then plays a bit differently, so with goals only those count.
fn test_replay(scene: &Path, file: &Path) -> Result<String, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("Cannot read it: {e}."))?;
    let mut rec = Replay::parse(&text)?;
    script::settle(&mut rec, Some(scene)).map_err(|e| e.1)?;
    let goals = goals::parse(&rec.goals)?;
    let (content, mut world) = game::read_scene(scene, rec.seed)?;
    let registry = game::registry_of(&world);
    goals.iter().try_for_each(|g| g.check_names(&registry))?;
    world.insert_resource(Store::read(rec.saved.iter().map(String::as_str))?);
    if let Some((f, a)) = rec.inputs.iter().find(|(_, a)| !content.accepts(a)) {
        return Err(format!(
            "The game has no action `{a}`, which is on frame {f}."
        ));
    }
    noir_rules::quit_on_error(&mut world);
    let (schedule, every) = (content.schedule(), rec.checkpoint_every);
    let taken = replay::run(&mut world, &schedule, rec.frames, &rec.inputs, every, &[])
        .expect("there is nothing to differ from");
    if let Some(e) = noir_rules::error(&world) {
        return Err(e.to_string());
    }
    if let Some(missed) = goals::missed(&goals, &world, &registry) {
        return Err(missed);
    }
    let differs = rec.checkpoints.iter().find(|c| !taken.contains(c));
    let mut said = format!("{} frames", world.frame());
    match (goals.len(), differs) {
        (0, Some((f, _))) => {
            return Err(format!(
                "It plays differently than when it was recorded, from frame {} or a bit earlier. Give it a `goal` line if only the end counts, or record it again.",
                f
            ));
        }
        (1, _) => said += ", its goal is reached",
        (n @ 2.., _) => said += &format!(", its {n} goals are reached"),
        _ => {}
    }
    if let Some((f, _)) = differs {
        said += &format!(" (by frame {f} it plays differently than when it was recorded)");
    }
    Ok(said)
}

/// `noir new NAME [--noira]`: a game crate with a starter scene, or a folder
/// with a scene and rules in Noira. Never overwrites.
fn new_game(args: &[String]) -> ExitCode {
    let (options, names): (Vec<_>, Vec<_>) = args.iter().partition(|a| a.starts_with("--"));
    let in_noira = !options.is_empty();
    let ([path], true) = (names.as_slice(), options.iter().all(|o| *o == "--noira")) else {
        eprintln!(
            "error: `noir new` takes one folder name, e.g. `noir new pong`, and `--noira` for a game in Noira.\n\n{USAGE}"
        );
        return ExitCode::from(2);
    };
    let dir = PathBuf::from(path);
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    let valid = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if !valid {
        eprintln!(
            "error: `{name}` can't be a game name. Use lowercase letters, digits, - and _, starting with a letter."
        );
        return ExitCode::from(2);
    }
    // Cargo keeps these for its own folders and won't build a program with one of them.
    if ["build", "deps", "examples", "incremental"].contains(&name.as_str()) {
        eprintln!(
            "error: `{name}` can't be a game name, because Cargo uses it for a build folder. Pick another one."
        );
        return ExitCode::from(2);
    }
    if !in_noira && let Err(e) = need_engine() {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }
    if dir.exists() {
        eprintln!(
            "error: `{path}` already exists. Pick a new name; noir new never overwrites files."
        );
        return ExitCode::from(2);
    }
    if in_noira {
        let made = fs::create_dir_all(&dir)
            .and_then(|()| fs::write(dir.join("main.scene"), STARTER_SCENE))
            .and_then(|()| fs::write(dir.join("main.na"), STARTER_RULES.replace("NAME", &name)))
            .and_then(|()| fs::write(dir.join(".gitignore"), "/dist\n/saved.*\n"));
        if let Err(e) = made {
            eprintln!("error: cannot create `{path}`: {e}. Check the parent folder is writable.");
            return ExitCode::from(2);
        }
        println!("created {path}: main.scene, main.na\nplay it: noir run --scene {path}");
        return ExitCode::SUCCESS;
    }
    let made = fs::create_dir_all(dir.join("src"))
        .and_then(|()| fs::write(dir.join("main.scene"), STARTER_SCENE))
        .and_then(|()| fs::write(dir.join("Cargo.toml"), starter_manifest(&name, &dir)))
        .and_then(|()| fs::write(dir.join("src/main.rs"), STARTER_MAIN.replace("NAME", &name)))
        .and_then(|()| fs::write(dir.join(".gitignore"), "/target\n/dist\n/saved.*\n"));
    if let Err(e) = made {
        eprintln!("error: cannot create `{path}`: {e}. Check the parent folder is writable.");
        return ExitCode::from(2);
    }
    println!(
        "created {path}: main.scene, src/main.rs, Cargo.toml\n\
         play it with its code:   cargo run --release --manifest-path {path}/Cargo.toml -- run\n\
         the scene alone, no code: noir run --scene {path}"
    );
    // The first build fails without these on Linux, so say so before it starts.
    let missing = NO_DEFAULTS.is_empty()
        && cfg!(target_os = "linux")
        && !std::process::Command::new("pkg-config")
            .args(["--exists", "alsa", "libudev"])
            .status()
            .is_ok_and(|s| s.success());
    if missing {
        println!(
            "building needs Linux packages that aren't installed; on Debian or Ubuntu run:\n\
             sudo apt install build-essential pkg-config libasound2-dev libudev-dev"
        );
    }
    ExitCode::SUCCESS
}

/// `noir export GAME [--web | --android] [--out DIR]`: a release build plus
/// its scene and assets, in one folder that runs anywhere on this platform,
/// or the browser player or an Android APK with the game's scene inside.
fn export_game(args: &[String]) -> ExitCode {
    let mut rest = args.iter();
    let (mut game, mut out, mut platform, mut bad) = (None, None, "desktop", false);
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--out" => out = rest.next().map(PathBuf::from),
            "--web" => platform = "web",
            "--android" => platform = "android",
            g if game.is_none() && !g.starts_with("--") => game = Some(PathBuf::from(g)),
            _ => bad = true,
        }
    }
    let Some(game) = game.filter(|_| !bad) else {
        eprintln!(
            "error: `noir export` takes a game folder, then `--web` or `--android` for those platforms and an optional `--out DIR`, e.g. `noir export games/pong --web`.\n\n{USAGE}"
        );
        return ExitCode::from(2);
    };
    let out = out.unwrap_or_else(|| {
        game.join(format!(
            "dist{}",
            match platform {
                "desktop" => String::new(),
                p => format!("-{p}"),
            }
        ))
    });
    if let Some(e) = noir_rules::not_a_game(&game).or_else(|| noir_rules::older_name(&game)) {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }
    if let Err(e) = check_export_folder(&game, &out) {
        eprintln!("error: {e} Nothing was changed.");
        return ExitCode::from(2);
    }
    if platform != "desktop" {
        return match export_player(&game, &out, platform) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(2)
            }
        };
    }
    // The check at the end runs the game from another folder.
    let out = std::path::absolute(&out).unwrap_or(out);
    let noira = noir_rules::find(&game).is_some();
    if !(noira || game.join("Cargo.toml").is_file()) || !game.join("main.scene").is_file() {
        eprintln!(
            "error: `{}` needs a main.scene, and a Cargo.toml or a {}. Make one with `noir new`.",
            game.display(),
            noir_rules::FILE
        );
        return ExitCode::from(2);
    }
    let start = std::time::Instant::now();
    let suffix = std::env::consts::EXE_SUFFIX;
    let built = if noira && plays_others() && !game.join("src/main.rs").is_file() {
        // The game is a copy of this program, which finds the rules next to it.
        let rules = game::read_scene(&game, 0)
            .and_then(|(_, world)| noir_rules::pack(&world, noir_rules::BuiltFor::ThisComputer));
        let exe = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"));
        let name = format!("{}{suffix}", crate_name(&game)).into();
        rules.and_then(|rules| Ok((exe?, name, Some(rules))))
    } else {
        let exe = match noira {
            true => build_noira_game(&game),
            false => exam::build_game(&game),
        };
        exe.map(|exe| {
            let name = PathBuf::from(exe.file_name().unwrap_or_default());
            (exe, name, None)
        })
    };
    let (exe, exe_name, rules) = match built {
        Ok(built) => built,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let copied = fs::create_dir_all(&out)
        .and_then(|()| remove_last_export(&out))
        .and_then(|()| {
            let _ = fs::remove_file(out.join(&exe_name));
            fs::copy(&exe, out.join(&exe_name))
        })
        .and_then(|_| {
            // Everything the game folder holds but its build, source and exam files,
            // subfolders included (TOOLS-2, TEST-3).
            let mut files = vec![exe_name.clone()];
            copy_tree(&game, &out, Path::new(""), &mut files, true)?;
            if let Some(rules) = rules {
                fs::write(out.join(noir_rules::PACKED), rules)?;
                files.push(noir_rules::PACKED.into());
            }
            fs::write(out.join(LICENSES_FILE), LICENSES)?;
            files.push(LICENSES_FILE.into());
            let list: String = files.iter().map(|f| format!("{}\n", f.display())).collect();
            fs::write(out.join(EXPORT_LIST), list)
        });
    if let Err(e) = copied {
        eprintln!(
            "error: cannot write `{}`: {e}. Check the folder is writable.",
            out.display()
        );
        return ExitCode::from(2);
    }
    // The export must start from its own folder: its scene, includes and all,
    // loads with the game's components (TOOLS-2).
    let check = std::process::Command::new(out.join(&exe_name))
        .args(["run", "--headless", "--frames", "1", "--result"])
        .arg(std::env::temp_dir().join(format!("noir-export-check-{}.json", std::process::id())))
        .current_dir(std::env::temp_dir())
        .output();
    match check {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            eprintln!(
                "error: the exported game doesn't start: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            );
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("error: cannot start the exported game: {e}");
            return ExitCode::from(2);
        }
    }
    let bytes = dir_size(&out);
    println!(
        "{}",
        serde_json::json!({"event": "exported", "dir": out.display().to_string(),
            "bytes": bytes, "secs": start.elapsed().as_secs_f64()})
    );
    ExitCode::SUCCESS
}

/// Where `path` really is, with every link followed, also when its end isn't there yet.
fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    use std::path::Component;
    let path = std::path::absolute(path)?;
    if let Ok(real) = path.canonicalize() {
        return Ok(real);
    }
    let mut parts = path.components();
    let last = parts.next_back();
    let before = real_path(parts.as_path())?;
    Ok(match last {
        Some(Component::Normal(name)) => before.join(name),
        Some(Component::ParentDir) => before.parent().unwrap_or(&before).into(),
        _ => before,
    })
}

/// Refuses an `out` where an export would go over the game that it copies, over another one, or
/// into itself. It changes nothing.
fn check_export_folder(game: &Path, out: &Path) -> Result<(), String> {
    let unread = |p: &Path, e: std::io::Error| format!("cannot read `{}`: {e}.", p.display());
    let real = real_path(out).map_err(|e| unread(out, e))?;
    let home = game.canonicalize().map_err(|e| unread(game, e))?;
    let refuse = |why: String| {
        Err(format!(
            "cannot export to `{}`: {why}. Pick a folder outside the game, or leave `--out` away and it goes into `dist` there.",
            out.display()
        ))
    };
    if real == home {
        return refuse("that is the game's own folder, and its files would be lost".into());
    }
    if home.starts_with(&real) {
        return refuse("the game itself is in there".into());
    }
    if noir_rules::find(&real).is_some() || real.join("Cargo.toml").is_file() {
        return refuse("there is a game in it already, and its files would be lost".into());
    }
    if let Ok(inside) = real.strip_prefix(&home) {
        let first = inside.components().next();
        let first = first.map(|c| c.as_os_str().to_string_lossy().into_owned());
        // Exports leave these out.
        let spare = |n: &String| n.starts_with("dist") || n == "build" || n == "target";
        if !first.as_ref().is_some_and(spare) {
            return refuse("it is in the game's folder, so the export would copy itself".into());
        }
    }
    // Writing through a link in the folder would reach the game as well.
    let mut left = vec![real.clone()];
    while let Some(dir) = left.pop().filter(|d| d.is_dir()) {
        for e in fs::read_dir(&dir).map_err(|e| unread(&dir, e))? {
            let e = e.map_err(|e| unread(&dir, e))?;
            let kind = e.file_type().map_err(|err| unread(&e.path(), err))?;
            if kind.is_dir() {
                left.push(e.path());
            } else if kind.is_symlink()
                && let Ok(to) = e.path().canonicalize()
                && to.starts_with(&home)
                && !to.starts_with(&real)
            {
                let link = e.path();
                let link = link.strip_prefix(&real).unwrap_or(&link).display();
                return refuse(format!("`{link}` in there is a link into the game"));
            }
        }
    }
    // The game can have links to folders elsewhere, and those are copied too.
    let mut left = vec![(home.clone(), vec![home.clone()])];
    while let Some((dir, above)) = left.pop() {
        for e in fs::read_dir(&dir).map_err(|e| unread(&dir, e))? {
            let e = e.map_err(|e| unread(&dir, e))?;
            let name = e.file_name();
            let name = name.to_string_lossy();
            if (above.len() == 1 && not_shipped(&name)) || dev_file(&name) {
                continue;
            }
            let from = e
                .path()
                .canonicalize()
                .map_err(|err| unread(&e.path(), err))?;
            let shown = e.path();
            let shown = shown.strip_prefix(&home).unwrap_or(&shown).display();
            if from.starts_with(&real) {
                return refuse(format!("`{shown}` of the game is a link into it"));
            }
            if from.is_dir() {
                if real.starts_with(&from) {
                    return refuse(format!(
                        "it is in `{shown}` of the game, so the export would copy itself"
                    ));
                }
                if above.contains(&from) {
                    return Err(format!(
                        "`{shown}` in the game is a link to a folder that it is in itself, so a copy would never end. Remove the link."
                    ));
                }
                let mut above = above.clone();
                above.push(from.clone());
                left.push((from, above));
            }
        }
    }
    Ok(())
}

/// The engine's source tree, where the web and Android players are built.
/// It is the checkout this binary was built from, or if that has moved, the
/// one that holds the binary or the current folder (TEST-17).
// shortcut: needs a NoirEngine checkout; ship the players prebuilt once games live outside the repo.
pub fn engine_root() -> PathBuf {
    let built_from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let near = [std::env::current_exe(), std::env::current_dir()];
    let near = near.iter().flatten().filter_map(|p| engine_above(p));
    match is_engine(&built_from) {
        true => built_from,
        false => near.into_iter().next().unwrap_or(built_from),
    }
}

fn is_engine(dir: &Path) -> bool {
    dir.join("crates/noir_player/Cargo.toml").is_file()
}

/// The engine checkout that `path` is inside of.
fn engine_above(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|d| is_engine(d)).map(PathBuf::from)
}

/// [`engine_root`], or how to get one.
fn need_engine() -> Result<PathBuf, String> {
    let root = engine_root();
    if is_engine(&root) {
        return Ok(root);
    }
    Err(format!(
        "this needs Rust and NoirEngine's source, and there is none in `{}`, where this `noir` was built. Get it with `git clone https://github.com/Noiraverse/NoirEngine` and run this inside it.",
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap_or(Path::new(""))
            .display()
    ))
}

/// The Android SDK: `ANDROID_HOME`, or where Android Studio installs it.
pub fn android_sdk() -> Option<PathBuf> {
    std::env::var_os("ANDROID_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("Android/Sdk")))
        .or_else(|| std::env::var_os("HOME").map(|d| Path::new(&d).join("Android/Sdk")))
        .filter(|p| p.is_dir())
}

/// `ANDROID_HOME`, `ANDROID_NDK_ROOT` and `JAVA_HOME` for cargo-apk, filled
/// in from the SDK and Android Studio's own Java when they aren't set.
fn android_env() -> Vec<(&'static str, PathBuf)> {
    let mut env = Vec::new();
    let Some(sdk) = android_sdk() else {
        return env;
    };
    if std::env::var_os("ANDROID_NDK_ROOT").is_none() {
        let newest = fs::read_dir(sdk.join("ndk"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .max();
        if let Some(ndk) = newest {
            env.push(("ANDROID_NDK_ROOT", ndk));
        }
    }
    if std::env::var_os("JAVA_HOME").is_none() {
        let jbr = Path::new(r"C:\Program Files\Android\Android Studio\jbr");
        if jbr.is_dir() {
            env.push(("JAVA_HOME", jbr.to_path_buf()));
        }
    }
    env.push(("ANDROID_HOME", sdk));
    env
}

/// The folder's name as a crate name.
fn crate_name(game: &Path) -> String {
    game.canonicalize()
        .ok()
        .and_then(|g| Some(g.file_name()?.to_string_lossy().replace('-', "_")))
        .unwrap_or_else(|| "game".into())
}

/// What an export is for.
#[derive(Clone, Copy, PartialEq)]
enum ExportTo {
    Desktop,
    Web,
    Android,
}

#[doc(hidden)]
pub use noir_rules::{Built, BuiltIn};

/// Runs one part of a frame of rules that `noir export` built into this game.
#[doc(hidden)]
pub fn play_built(built: &Built, world: &mut noir_core::World, event: usize) -> Result<(), String> {
    noir_rules::play_built(built, full_registry, world, event)
}

/// Everything that a scene of this game can use.
fn full_registry() -> Result<Registry, String> {
    let mut r = game::registry();
    noir_core::rules::declare(&mut r)?;
    Ok(r)
}

/// The rules in `game`'s Noira file as a Rust module, or nothing if it has
/// none. They are built as libraries, which go into `dir`.
fn compiled_rules(game: &Path, dir: &Path, to: ExportTo) -> std::io::Result<String> {
    if noir_rules::find(game).is_none() {
        return Ok(String::new());
    }
    let rules = game::read_scene(game, 0).and_then(|(_, world)| {
        let built = match to {
            ExportTo::Desktop => noir_rules::BuiltFor::ThisComputer,
            ExportTo::Android => noir_rules::BuiltFor::Android,
            ExportTo::Web => noir_rules::BuiltFor::Web,
        };
        let (module, libraries) = noir_rules::built(&world, built)?;
        fs::create_dir_all(dir)
            .and_then(|()| {
                let mut files = libraries.iter();
                files.try_for_each(|(name, bytes)| {
                    let file = dir.join(name);
                    fs::create_dir_all(file.parent().unwrap_or(dir))?;
                    fs::write(file, bytes)
                })
            })
            .map(|()| module)
            .map_err(|e| format!("cannot write `{}`: {e}", dir.display()))
    });
    rules.map_err(|mut e| {
        // Only the game's own build knows what its Rust code registers.
        if game.join("src/main.rs").is_file() && e.contains("component") {
            e += " A game with a main.na can't be exported if its scene or rules use a component added in Rust. Declare it in main.na instead.";
        }
        std::io::Error::other(e)
    })
}

/// Builds a game with a Noira file for this computer and returns the
/// executable. Its rules are compiled, with the game's `src/main.rs` if it
/// has one, in a generated crate in `target/player/GAME-desktop`.
fn build_noira_game(game: &Path) -> Result<PathBuf, String> {
    let root = need_engine()?;
    let name = crate_name(game);
    let dir = root.join("target/player").join(format!("{name}-desktop"));
    write_player_crate(&root, game, &dir, &name, ExportTo::Desktop)
        .map_err(|e| format!("cannot build the game in `{}`: {e}", dir.display()))?;
    exam::build_in(&dir, Some(&root.join("target/player-build")))
}

/// Exports `game` for the browser or Android player into `out`. The game's
/// `src/main.rs` is built into the player through a small generated crate
/// in `target/player/GAME`, where the player stands in for `noir_cli`.
pub fn export_player(game: &Path, out: &Path, platform: &str) -> Result<serde_json::Value, String> {
    let scene_file = game.join("main.scene");
    let code = game.join("src/main.rs").is_file() || noir_rules::find(game).is_some();
    if !scene_file.is_file() || !code {
        return Err(format!(
            "`{}` needs a main.scene, and a src/main.rs or a {}. Make one with `noir new`.",
            game.display(),
            noir_rules::FILE
        ));
    }
    let start = std::time::Instant::now();
    if platform == "web"
        && let Some(sha) = WEB_PLAYER
        && plays_others()
        && !game.join("src/main.rs").is_file()
    {
        export_packed_web(game, out, sha)?;
        return Ok(exported_player(
            platform,
            out,
            &out.join("index.html"),
            start,
        ));
    }
    let root = need_engine()?;
    let name = crate_name(game);
    let crate_dir = root.join("target/player").join(&name);
    // Its own folder, shared by all exports: in `target`, the workspace's web
    // build of the player overwrites this one, which is built differently, and
    // the next export then failed to compile.
    let built = root.join("target/player-build");
    let wrap = |e: std::io::Error| format!("cannot write `{}`: {e}", crate_dir.display());
    let to = match platform {
        "web" => ExportTo::Web,
        _ => ExportTo::Android,
    };
    write_player_crate(&root, game, &crate_dir, &name, to).map_err(wrap)?;
    let run = |what: &str, cmd: &mut std::process::Command| -> Result<(), String> {
        match cmd.output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                let tail: Vec<&str> = err
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .rev()
                    .take(4)
                    .collect();
                Err(format!("{what} failed: {}", tail.join(" | ")))
            }
            Err(e) => Err(format!("cannot run {what}: {e}")),
        }
    };
    let cargo = |args: &[&str]| {
        let mut c = std::process::Command::new("cargo");
        c.current_dir(&crate_dir)
            .env("CARGO_TARGET_DIR", &built)
            .args(args);
        c
    };
    let io = |e: std::io::Error| format!("cannot write `{}`: {e}", out.display());
    fs::create_dir_all(out).map_err(io)?;
    let file = if platform == "web" {
        run(
            "the wasm build (it needs `rustup target add wasm32-unknown-unknown`)",
            &mut cargo(&[
                "build",
                "--lib",
                "--release",
                "--target",
                "wasm32-unknown-unknown",
            ]),
        )?;
        let wasm = built
            .join("wasm32-unknown-unknown/release")
            .join(format!("{name}_player.wasm"));
        run(
            "wasm-bindgen (it needs wasm-bindgen-cli at the version in Cargo.lock)",
            std::process::Command::new("wasm-bindgen")
                .args([
                    "--target",
                    "web",
                    "--no-typescript",
                    "--out-name",
                    "noir_player",
                    "--out-dir",
                ])
                .arg(out.join("pkg"))
                .arg(&wasm),
        )?;
        fs::copy(root.join("web/index.html"), out.join("index.html")).map_err(io)?;
        let _ = fs::remove_file(out.join("main.scene"));
        fs::copy(&scene_file, out.join("main.scene")).map_err(io)?;
        out.join("index.html")
    } else {
        fs::create_dir_all(crate_dir.join("assets")).map_err(wrap)?;
        fs::copy(&scene_file, crate_dir.join("assets/main.scene")).map_err(wrap)?;
        let mut cmd = cargo(&["apk", "build", "--lib", "--release"]);
        for (var, value) in android_env() {
            cmd.env(var, value);
        }
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
        if std::env::var_os("CARGO_APK_RELEASE_KEYSTORE").is_none()
            && let Some(home) = home
        {
            // The SDK's debug key: fine for testing and sideloading, not for a store.
            cmd.env(
                "CARGO_APK_RELEASE_KEYSTORE",
                Path::new(&home).join(".android/debug.keystore"),
            )
            .env("CARGO_APK_RELEASE_KEYSTORE_PASSWORD", "android");
        }
        run(
            "cargo apk build (it needs cargo-apk, the Android SDK and NDK in ANDROID_HOME and ANDROID_NDK_ROOT, and JAVA_HOME for keytool)",
            &mut cmd,
        )?;
        let apk = out.join(format!("{name}.apk"));
        fs::copy(built.join(format!("release/apk/{name}.apk")), &apk).map_err(io)?;
        apk
    };
    fs::write(out.join(LICENSES_FILE), LICENSES).map_err(io)?;
    Ok(exported_player(platform, out, &file, start))
}

fn exported_player(
    platform: &str,
    out: &Path,
    file: &Path,
    start: std::time::Instant,
) -> serde_json::Value {
    serde_json::json!({"event": "exported", "platform": platform,
        "dir": out.display().to_string(), "file": file.display().to_string(),
        "bytes": dir_size(out), "secs": start.elapsed().as_secs_f64()})
}

/// The license texts of the crates that this program and exported games are built from.
const LICENSES: &str = include_str!("../../../THIRD-PARTY-LICENSES.txt");
const LICENSES_FILE: &str = "engine-licenses.txt";

/// The SHA-256 of the ready-made player for web pages in the same release as
/// this `noir`. `tools/web_player.py` makes it. A `noir` that isn't from a
/// release has none, and builds the player itself.
const WEB_PLAYER: Option<&str> = option_env!("NOIR_WEB_PLAYER");
const WEB_PLAYER_FILE: &str = "noir-web.player";

/// Whether this program can be a player for any game. Another game's program
/// has that game's code in it, and a debug build is slow.
fn plays_others() -> bool {
    GAME.get().is_none() && !cfg!(debug_assertions)
}

/// Exports a game whose rules are all in Noira for the web without building
/// anything: the ready-made player, the finished rules and the game's files.
fn export_packed_web(game: &Path, out: &Path, sha: &str) -> Result<(), String> {
    let (_, world) = game::read_scene(game, 0)?;
    let rules = noir_rules::pack(&world, noir_rules::BuiltFor::Web)?;

    let version = version();
    let version = version.split(' ').next().unwrap_or_default();
    let place = cache()?.join(format!("noir-web-{version}-{sha}.player"));
    let url = format!(
        "https://github.com/Noiraverse/NoirEngine/releases/download/v{version}/{WEB_PLAYER_FILE}"
    );
    noir_rules::download(&place, sha, &url)
        .map_err(|e| format!("cannot get the player for web pages from {url}: {e}"))?;
    let player =
        fs::read(&place).map_err(|e| format!("cannot read `{}`: {e}.", place.display()))?;
    let player = noir_rules::unpack_files(&player)
        .ok_or_else(|| format!("`{}` is damaged. Delete it and try again.", place.display()))?;

    let read = |e: std::io::Error| format!("cannot read the files of `{}`: {e}", game.display());
    let copies = std::env::temp_dir().join(format!("noir-export-web-{}", std::process::id()));
    let mut names = Vec::new();
    let copied = fs::create_dir_all(&copies)
        .and_then(|()| copy_tree(game, &copies, Path::new(""), &mut names, true));
    let files = copied.and_then(|()| {
        names.retain(|f| player_file(f));
        let files = names.iter().map(|f| {
            let name = f.to_string_lossy().replace('\\', "/");
            Ok((name, fs::read(copies.join(f))?))
        });
        files.collect::<std::io::Result<Vec<_>>>()
    });
    let _ = fs::remove_dir_all(&copies);
    let files = noir_rules::pack_files(&files.map_err(read)?);

    let write = || {
        fs::create_dir_all(out.join("pkg"))?;
        for (name, bytes) in player {
            if name == "index.html" {
                let page = String::from_utf8_lossy(bytes);
                let page = page.replacen("<html ", "<html data-game=\"packed\" ", 1);
                fs::write(out.join(name), page)?;
            } else {
                fs::write(out.join("pkg").join(name), bytes)?;
            }
        }
        let _ = fs::remove_file(out.join("main.scene"));
        fs::copy(game.join("main.scene"), out.join("main.scene"))?;
        fs::write(out.join(LICENSES_FILE), LICENSES)?;
        fs::write(out.join(noir_rules::PACKED), &rules)?;
        fs::write(out.join(noir_rules::FILES), &files)
    };
    write().map_err(|e| format!("cannot write `{}`: {e}", out.display()))
}

/// NoirEngine's folder for files that it can get again.
pub(crate) fn cache() -> Result<PathBuf, String> {
    let folder = |variable: &str, name: &str| {
        let place = PathBuf::from(std::env::var_os(variable)?);
        place.is_absolute().then(|| place.join(name))
    };
    let found = match cfg!(windows) {
        true => folder("LOCALAPPDATA", "NoirEngine"),
        false => {
            folder("XDG_CACHE_HOME", "noirengine").or_else(|| folder("HOME", ".cache/noirengine"))
        }
    };
    found.ok_or("cannot find your cache folder, because its environment variable isn't set.".into())
}

/// Writes the crate that builds `game`'s code into the player: a copy of its
/// `src` whose `main.rs` stays the crate root, so its modules and `crate::`
/// paths still work (TOOLS-5), entry points that run `main` before the
/// player starts, and the workspace's Cargo.lock so the build uses the same
/// dependency versions. Rules in Noira go in as Rust. With `desktop` it's the
/// same game for this computer, run by `noir_cli`, and no player.
fn write_player_crate(
    root: &Path,
    game: &Path,
    dir: &Path,
    name: &str,
    to: ExportTo,
) -> std::io::Result<()> {
    let libraries = dir.join(noir_rules::ANDROID_LIBRARIES);
    let _ = fs::remove_dir_all(&libraries);
    let rules = compiled_rules(game, dir, to)?;
    let libraries = match libraries.is_dir() {
        true => format!("runtime_libs = {:?}\n", noir_rules::ANDROID_LIBRARIES),
        false => String::new(),
    };
    let desktop = to == ExportTo::Desktop;
    if game.join("src/lib.rs").exists() {
        return Err(std::io::Error::other(
            "web and Android exports need the game's code in src/main.rs and its modules; move what is in src/lib.rs there",
        ));
    }
    let src = dir.join("src");
    let _ = fs::remove_dir_all(&src);
    fs::create_dir_all(&src)?;
    let code = if game.join("src/main.rs").is_file() {
        copy_tree(game, dir, Path::new("src"), &mut Vec::new(), false)?;
        fs::read_to_string(game.join("src/main.rs"))?
    } else {
        NO_CODE_MAIN.into()
    };
    // The game's files go inside the player, which has no game folder to
    // read them from (TEST-4).
    let files = dir.join("files");
    let _ = fs::remove_dir_all(&files);
    fs::create_dir_all(&files)?;
    let mut kept = Vec::new();
    copy_tree(game, &files, Path::new(""), &mut kept, true)?;
    kept.retain(|f| player_file(f));
    let list: String = kept
        .iter()
        .map(|f| {
            let f = f.to_string_lossy().replace('\\', "/");
            format!("    ({f:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/files/{f}\"))),\n")
        })
        .collect();
    let set_rules = match rules.is_empty() {
        true => "",
        false => "noir_core::rules::set(crate::noira_rules::rules());",
    };
    let entry = if desktop {
        DESKTOP_ENTRY.to_string()
    } else {
        PLAYER_ENTRY.replace("    // FILES\n", &list)
    };
    let entry = entry.replace("// RULES", set_rules);
    fs::write(src.join("main.rs"), code + &rules + &entry)?;
    let crates = root.join("crates").canonicalize()?;
    let path = |c: &str| crates.join(c).display().to_string().replace('\\', "/");
    let path = |c: &str| path(c).trim_start_matches("//?/").to_string();
    if desktop {
        fs::write(
            src.join("start.rs"),
            format!(
                "fn main() -> impl std::process::Termination {{\n    {name}_game::start()\n}}\n"
            ),
        )?;
        fs::write(
            dir.join("Cargo.toml"),
            format!(
                r#"# Generated by `noir export`; changes are overwritten.
[package]
name = "{name}_game"
version = "0.0.1"
edition = "2024"
publish = false
autobins = false

[lib]
path = "src/main.rs"

[[bin]]
name = "{name}"
path = "src/start.rs"

[lints.rust]
dead_code = "allow"
unused_imports = "allow"

[dependencies]
noir_cli = {{ path = "{cli}"{NO_DEFAULTS} }}
noir_core = {{ path = "{core}" }}
noir_physics = {{ path = "{physics}" }}

[workspace]
"#,
                cli = path("noir_cli"),
                core = path("noir_core"),
                physics = path("noir_physics"),
            ),
        )?;
        fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
        return Ok(());
    }
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            r#"# Generated by `noir export`; changes are overwritten.
[package]
name = "{name}_player"
version = "0.0.1"
edition = "2024"
publish = false
autobins = false

[lib]
crate-type = ["cdylib"]
path = "src/main.rs"

[lints.rust]
dead_code = "allow"
unused_imports = "allow"

[dependencies]
# The player stands in for noir_cli, so the game's `noir_cli::GameDef` is the player's.
noir_cli = {{ package = "noir_player", path = "{player}", default-features = false }}
noir_core = {{ path = "{core}" }}
noir_physics = {{ path = "{physics}" }}

[package.metadata.android]
package = "noirengine.game.{name}"
apk_name = "{name}"
assets = "assets"
build_targets = ["aarch64-linux-android", "x86_64-linux-android"]
{libraries}
[package.metadata.android.sdk]
min_sdk_version = 26
target_sdk_version = 35

[package.metadata.android.application]
label = "{name}"
theme = "@android:style/Theme.NoTitleBar.Fullscreen"

[package.metadata.android.application.activity]
# The player handles these itself; any other change would restart the activity.
config_changes = "orientation|screenSize|smallestScreenSize|screenLayout|keyboard|keyboardHidden|navigation|uiMode|density|fontScale|locale|layoutDirection"

[workspace]
"#,
            player = path("noir_player"),
            core = path("noir_core"),
            physics = path("noir_physics"),
        ),
    )?;
    fs::copy(root.join("Cargo.lock"), dir.join("Cargo.lock"))?;
    Ok(())
}

/// The code of a game that has only a scene and rules.
const NO_CODE_MAIN: &str = "fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new().run()
}
";

/// Added to the end of a game's `main.rs` when it's built for this computer.
const DESKTOP_ENTRY: &str = r#"
/// Generated by `noir export`: runs the game with its rules.
pub fn start() -> impl std::process::Termination {
    // RULES
    crate::main()
}
"#;

/// Added to the end of a game's `main.rs` in its player crate. It is a module
/// so its names can't clash with the game's, such as the prelude's `play`.
const PLAYER_ENTRY: &str = r#"
/// Generated by `noir export`: runs the game inside the player.
#[allow(missing_docs)]
mod noir_player_entry {
    static FILES: &[(&str, &[u8])] = &[
    // FILES
    ];

    #[cfg(target_arch = "wasm32")]
    #[noir_cli::wasm_bindgen::prelude::wasm_bindgen(wasm_bindgen = noir_cli::wasm_bindgen)]
    pub fn play(scene: Option<String>, seed: u64) -> Result<(), String> {
        // RULES
        let _ = crate::main();
        noir_cli::set_files(FILES);
        noir_cli::start_web(scene, seed)
    }

    #[cfg(target_os = "android")]
    #[unsafe(no_mangle)]
    fn android_main(app: noir_cli::winit::platform::android::activity::AndroidApp) {
        // RULES
        let _ = crate::main();
        noir_cli::set_files(FILES);
        noir_cli::start_android(app);
    }
}
"#;

/// Whether the web and Android players can use a file: the kinds that
/// scenes, the renderer and the mixer read.
fn player_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some(
            "scene"
                | "txt"
                | "tmx"
                | "tsx"
                | "png"
                | "jpg"
                | "jpeg"
                | "gltf"
                | "glb"
                | "bin"
                | "ttf"
                | "otf"
                | "wav"
                | "ogg"
        )
    )
}

/// Whether this program is a game that `noir export` made.
fn is_exported() -> bool {
    let exe = std::env::current_exe().ok();
    exe.is_some_and(|exe| exe.with_file_name(EXPORT_LIST).is_file())
}

/// Lists the files an export wrote, so the next export can remove them first.
const EXPORT_LIST: &str = ".noir-export";

/// Top-level names in a game folder that a player doesn't need.
fn not_shipped(name: &str) -> bool {
    matches!(
        name,
        "target"
            | "build"
            | "src"
            | "golden"
            | "Cargo.toml"
            | "Cargo.lock"
            | "noi.txt"
            | "exam.goal"
            | "exam.replay"
            | "noir-result.json"
            | "tests"
            | "scripts"
            | "tools"
            | game::BINDINGS_FILE
            | game::SAVED_FILE
            | game::DAMAGED_FILE
            | EXPORT_LIST
    ) || name.starts_with("dist")
        || name.starts_with('.')
}

/// Development files an export leaves behind wherever they are: replays,
/// exam goals, code, rules (they're compiled in), scripts and notes.
fn dev_file(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some(
            "replay"
                | "goal"
                | "na"
                | "noi"
                | "noira"
                | "rs"
                | "py"
                | "sh"
                | "ps1"
                | "bat"
                | "cmd"
                | "md"
        )
    )
}

/// Copies `from` into `to` with every subfolder, following links, and adds
/// each file's path (relative to the export) to `files`. At the top level it
/// skips what [`not_shipped`] names, and with `ship` it also skips
/// [`dev_file`]s everywhere, as an export does; copying code keeps them.
pub(crate) fn copy_tree(
    from: &Path,
    to: &Path,
    rel: &Path,
    files: &mut Vec<PathBuf>,
    ship: bool,
) -> std::io::Result<()> {
    for e in fs::read_dir(from.join(rel))? {
        let e = e?;
        let name = e.file_name();
        let shown = name.to_string_lossy();
        if (rel.as_os_str().is_empty() && not_shipped(&shown)) || (ship && dev_file(&shown)) {
            continue;
        }
        let rel = rel.join(&name);
        // fs::metadata follows links, so a linked asset folder is copied too.
        let meta = fs::metadata(e.path())?;
        if meta.is_dir() {
            fs::create_dir_all(to.join(&rel))?;
            copy_tree(from, to, &rel, files, ship)?;
        } else if meta.is_file() {
            // A read-only file from the last export would refuse to be overwritten.
            let _ = fs::remove_file(to.join(&rel));
            fs::copy(e.path(), to.join(&rel))?;
            files.push(rel);
        }
    }
    Ok(())
}

/// Removes the files the last export into `out` wrote, and only those (TOOLS-7).
fn remove_last_export(out: &Path) -> std::io::Result<()> {
    if let Ok(list) = fs::read_to_string(out.join(EXPORT_LIST)) {
        for f in list.lines().filter(|l| !l.is_empty()) {
            if noir_core::scene::inside_folder(f).is_ok() {
                let _ = fs::remove_file(out.join(f));
            }
        }
    }
    for f in [game::BINDINGS_FILE, game::SAVED_FILE, game::DAMAGED_FILE] {
        let _ = fs::remove_file(out.join(f));
    }
    Ok(())
}

/// Total bytes of the files under `dir`.
pub fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            _ => e.metadata().map(|m| m.len()).unwrap_or(0),
        })
        .sum()
}

/// Runs a headless game that only moves when a control client says so.
fn controlled(mut game: Game<'_>, listener: TcpListener) -> game::Session {
    game.headless = true;
    let (tx, rx) = mpsc::channel::<control::Incoming>();
    control::serve(listener, move |inc| tx.send(inc).is_ok());
    let mut last = None;
    while !game.done() {
        let Ok(inc) = rx.recv() else { break };
        let reply = game.handle(&inc.line);
        let _ = inc.reply.send(reply.to_string());
        last = Some(inc.written);
    }
    // Exiting before the server thread writes the last reply (the quit) lost it (TOOLS-4).
    if let Some(w) = last {
        let _ = w.recv_timeout(std::time::Duration::from_secs(2));
    }
    game.into_session()
}

/// Runs an online game without a window, as fast as the other side lets it.
fn unattended(mut game: Game<'_>) -> game::Session {
    use online::Link::{Drifted, Left};
    while !game.done() && !matches!(game.link(), Some(Left | Drifted(_))) {
        if !game.step() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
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
        return Err(format!("unknown command `{cmd}`. See the commands below."));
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
            "--profile" => out.profile = true,
            "--debug" => out.debug = true,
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
            "--goal" => out.goals.push(value()?.clone()),
            "--saved" => out.saved = Some(value()?.into()),
            "--record" => out.record = Some(value()?.into()),
            "--log" => out.log = Some(value()?.into()),
            "--result" => out.result = Some(value()?.into()),
            "--control" => out.control = Some(control::parse_addr(value()?)?),
            "--host" => {
                let v = value()?;
                out.host = Some(v.parse().map_err(|_| {
                    format!("`--host` needs a port from 0 to 65535, such as 7878, got `{v}`.")
                })?);
            }
            "--join" => out.join = Some(value()?.clone()),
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
    if out.host.is_some() && out.join.is_some() {
        return Err(
            "`--host` and `--join` can't be combined: one player hosts, the other joins.".into(),
        );
    }
    if out.host.is_some() || out.join.is_some() {
        for (flag, set) in [
            ("--replay", out.replay.is_some()),
            ("--control", out.control.is_some()),
            ("--saved", out.saved.is_some()),
            ("--screenshot", !out.screenshots.is_empty()),
        ] {
            if set {
                return Err(format!(
                    "`{flag}` can't be used in an online game. Remove it, or remove `--host` or `--join`."
                ));
            }
        }
        if out.join.is_some() && out.seed.is_some() {
            return Err(
                "`--seed` can't be used with `--join`: the host's seed counts. Remove `--seed`."
                    .into(),
            );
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
    if out.debug && out.headless && out.screenshots.is_empty() && out.control.is_none() {
        return Err("`--debug` draws over pictures, and this run makes none. Add `--screenshot 60:shot.png`, or leave out `--headless`.".into());
    }
    if out.replay.is_some() {
        for (flag, set) in [
            ("--seed", out.seed.is_some()),
            ("--frames", out.frames.is_some()),
            ("--checkpoint-every", out.checkpoint_every.is_some()),
            ("--saved", out.saved.is_some()),
        ] {
            if set {
                let how = match flag {
                    "--saved" => " in lines such as `saved best Counter value=40`",
                    _ => "",
                };
                return Err(format!(
                    "`{flag}` cannot be used with `--replay`; the replay file sets it{how}. Remove `{flag}`."
                ));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_crate_is_in_the_notices() {
        let lock = include_str!("../../../Cargo.lock").replace("\r\n", "\n");
        let notices = include_str!("../../../THIRD-PARTY-NOTICES.md");
        let (direct, rest) = notices.split_once("## Noira").unwrap();
        let (_, every) = rest.split_once("## Every crate in the build").unwrap();
        let named = |text: &str, key: &str| {
            let line = text.lines().find(|l| l.starts_with(key))?;
            Some(line.split('"').nth(1)?.to_string())
        };
        let mut count = 0;
        for package in lock
            .split("[[package]]")
            .filter(|p| p.contains("source = "))
        {
            let (name, version) = (named(package, "name"), named(package, "version"));
            let row = format!("| {} | {} |", name.unwrap(), version.unwrap());
            assert!(
                every.contains(&row),
                "{row} is missing. Run `python3 tools/licenses.py`."
            );
            count += 1;
        }
        assert!(count > 100, "{count}");
        for row in direct.lines().filter(|l| l.contains(" | ")).skip(1) {
            let mut cells = row.split(" | ");
            let start = format!("{} | {} |", cells.next().unwrap(), cells.next().unwrap());
            assert!(every.contains(&start), "{start} isn't in the build");
        }
        let noira = include_str!("../../noir_rules/noira.txt");
        let noira = noira.split_whitespace().nth(1).unwrap();
        assert!(rest.contains(&format!("/Noira) | {noira} |")), "{noira}");
        for needed in [
            &format!("Noira {noira}"),
            "NoirEngine",
            "draco-core 2",
            "meshopt-pure 1",
            "basisu 0",
            "rapier2d 0",
            "wgpu 31",
        ] {
            assert!(LICENSES.contains(needed), "{needed}");
        }
    }

    #[test]
    fn an_export_can_go_beside_the_game_or_into_dist() {
        let dir = std::env::temp_dir().join(format!("noir-export-to-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let game = dir.join("game");
        fs::create_dir_all(game.join("levels")).unwrap();
        fs::create_dir_all(dir.join("old")).unwrap();
        // An earlier export has the scene, and no rules or code.
        for file in [
            "game/main.scene",
            "game/main.na",
            "old/main.scene",
            "old/.noir-export",
        ] {
            fs::write(dir.join(file), "").unwrap();
        }
        for out in [
            "game/dist",
            "game/dist-web",
            "game/dist/a/b",
            "game/build/x",
            "old",
            "new",
            "game2",
            "gam",
            "a/b/../c",
        ] {
            assert_eq!(check_export_folder(&game, &dir.join(out)), Ok(()), "{out}");
        }
        for out in ["game", "game/", "game/disk", "game/levels/dist", ""] {
            assert!(check_export_folder(&game, &dir.join(out)).is_err(), "{out}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn export_copies_subfolders_and_sums_sizes() {
        // TOOLS-2 and TEST-3: only one level of a few named folders used to be copied.
        let root = std::env::temp_dir().join(format!("noir-export-test-{}", std::process::id()));
        let (game, out) = (root.join("game"), root.join("out"));
        fs::create_dir_all(game.join("art/ships")).unwrap();
        fs::create_dir_all(game.join("src")).unwrap();
        fs::create_dir_all(game.join("prefabs")).unwrap();
        fs::write(game.join("art/ships/a.png"), [0u8; 10]).unwrap();
        fs::write(game.join("prefabs/enemy.scene"), [0u8; 5]).unwrap();
        fs::write(game.join("src/main.rs"), [0u8; 99]).unwrap();
        fs::write(game.join("Cargo.toml"), [0u8; 99]).unwrap();
        // Development files stay behind at any depth: replays, scripts, notes.
        fs::create_dir_all(game.join("tests/runs")).unwrap();
        fs::write(game.join("tests/runs/win.replay"), [0u8; 9]).unwrap();
        fs::write(game.join("art/notes.md"), [0u8; 9]).unwrap();
        fs::write(game.join("bot.py"), [0u8; 9]).unwrap();
        fs::write(game.join("play.sh"), [0u8; 9]).unwrap();
        fs::create_dir_all(&out).unwrap();
        let mut files = Vec::new();
        copy_tree(&game, &out, Path::new(""), &mut files, true).unwrap();
        assert_eq!(dir_size(&out), 15);
        assert_eq!(files.len(), 2);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_player_crate_has_all_of_a_games_code() {
        // TOOLS-5: only main.rs was copied, so a game with modules didn't build.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let tmp = std::env::temp_dir().join(format!("noir-player-test-{}", std::process::id()));
        let (game, out) = (tmp.join("game"), tmp.join("out"));
        fs::create_dir_all(game.join("src/logic")).unwrap();
        fs::write(
            game.join("src/main.rs"),
            "mod distance;\nmod logic;\nfn main() {}\n",
        )
        .unwrap();
        fs::write(game.join("src/distance.rs"), "").unwrap();
        fs::write(game.join("src/logic/mod.rs"), "").unwrap();
        // TEST-4: included scenes and tilemaps are built into the player.
        fs::create_dir_all(game.join("levels")).unwrap();
        fs::write(game.join("levels/one.txt"), "##\n").unwrap();
        fs::write(game.join("enemy.scene"), "noir-scene 1\n").unwrap();
        // One main.scene never names: game code picks it at run time.
        fs::write(game.join("levels/two.scene"), "noir-scene 1\n").unwrap();
        // Images, models and sounds go in; a file the player can't read stays out.
        fs::write(game.join("levels/Tiles.PNG"), [0xFF, 0]).unwrap();
        fs::write(game.join("levels/tiles.psd"), "").unwrap();
        // A module deleted since the last export must go.
        fs::create_dir_all(out.join("src")).unwrap();
        fs::write(out.join("src/old.rs"), "").unwrap();
        write_player_crate(&root, &game, &out, "demo", ExportTo::Web).unwrap();
        let main = fs::read_to_string(out.join("src/main.rs")).unwrap();
        assert!(main.starts_with("mod distance;") && main.contains("noir_player_entry"));
        assert!(out.join("src/distance.rs").exists() && out.join("src/logic/mod.rs").exists());
        assert!(!out.join("src/old.rs").exists());
        assert!(
            main.contains(r#"("levels/one.txt", include_bytes!"#),
            "{main}"
        );
        assert!(main.contains(r#"("enemy.scene", include_bytes!"#), "{main}");
        assert!(
            main.contains(r#"("levels/two.scene", include_bytes!"#),
            "{main}"
        );
        assert!(out.join("files/levels/one.txt").exists());
        assert!(main.contains(r#"("levels/Tiles.PNG", include_bytes!"#) && !main.contains("psd"));
        assert!(is_engine(&engine_root()) && engine_above(&root.join("docs/guide.md")).is_some());
        assert!(engine_above(&tmp).is_none());
        fs::write(game.join("src/lib.rs"), "").unwrap();
        assert!(write_player_crate(&root, &game, &out, "demo", ExportTo::Web).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }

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
        assert!(err("run --headless --debug").contains("Add `--screenshot"));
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
