//! A running game that keys, agents and windows all drive the same way.
//!
//! Every input, from a keyboard or from the control channel, becomes an
//! action queued for the next frame, so it lands on a known frame and is
//! recorded like any other input.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use noir_core::replay::{Divergence, Runner};
use noir_core::sample::{self, Position, Velocity};
use noir_core::scene::{self, Registry};
use noir_core::{Schedule, World};
use noir_render::{Frame, Offscreen, pixel_hash, sample_frame, scene_frame, write_png};
use serde_json::{Value, json};
use winit::keyboard::KeyCode;

/// Size of screenshots: the sample's 320x180 world at 2x.
pub const SHOT_SIZE: (u32, u32) = (640, 360);

/// What a run plays: the built-in sample or a scene file.
pub enum Content {
    Sample,
    Scene {
        path: PathBuf,
        view: [f32; 2],
        clear: [u8; 4],
        modified: Option<SystemTime>,
    },
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Components scene files may use.
pub fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}

/// Reads a scene file. A directory means its `main.scene`.
pub fn read_scene(path: &Path, seed: u64) -> Result<(Content, World), String> {
    let path = if path.is_dir() {
        path.join("main.scene")
    } else {
        path.to_path_buf()
    };
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "cannot read scene `{}`: {e}. Check the path.",
            path.display()
        )
    })?;
    let s = scene::load(&text, &registry(), seed)
        .map_err(|e| format!("scene `{}`, {e}", path.display()))?;
    let content = Content::Scene {
        modified: modified(&path),
        path,
        view: s.view,
        clear: s.clear,
    };
    Ok((content, s.world))
}

impl Content {
    pub fn schedule(&self) -> Schedule {
        match self {
            Content::Sample => sample::schedule(),
            Content::Scene { .. } => noir_physics::scene_schedule(),
        }
    }

    /// What to draw for `world`.
    pub fn frame(&self, world: &World) -> Frame {
        match self {
            Content::Sample => sample_frame(world),
            Content::Scene { view, clear, .. } => scene_frame(world, *view, *clear),
        }
    }

    /// A mixer with the built-in sounds plus any WAV files in the scene's
    /// `sounds/` folder.
    pub fn mixer(&self) -> Result<noir_audio::Mixer, String> {
        let mut m = noir_audio::Mixer::new();
        if let Content::Scene { path, .. } = self {
            let dir = path.parent().unwrap_or(Path::new(".")).join("sounds");
            m.load_dir(&dir)?;
        }
        Ok(m)
    }

    /// Actions inputs may name.
    pub fn actions(&self) -> &'static [&'static str] {
        match self {
            Content::Sample => &sample::ACTIONS,
            // shortcut: scenes have no actions until games can register them (Pong needs this).
            Content::Scene { .. } => &[],
        }
    }
}

/// A screenshot written during the run.
pub struct Shot {
    pub frame: u64,
    pub path: PathBuf,
    pub pixel_hash: u64,
}

/// Renders the world offscreen and writes `path`. Opens the GPU on first
/// use. Errors carry the exit code to use: 3 for GPU trouble, 2 for files.
pub fn take_shot(
    offscreen: &mut Option<Offscreen>,
    content: &Content,
    world: &World,
    path: &Path,
) -> Result<Shot, (u8, String)> {
    let gpu = |e: noir_render::RenderError| (3, format!("cannot take screenshots: {e}"));
    if offscreen.is_none() {
        *offscreen = Some(Offscreen::new(SHOT_SIZE.0, SHOT_SIZE.1).map_err(gpu)?);
    }
    let o = offscreen.as_mut().expect("opened above");
    let px = o.render(&content.frame(world)).map_err(gpu)?;
    write_png(path, SHOT_SIZE.0, SHOT_SIZE.1, &px).map_err(|e| (2, e.0))?;
    Ok(Shot {
        frame: world.frame(),
        path: path.to_path_buf(),
        pixel_hash: pixel_hash(&px),
    })
}

/// What a key does in the sample.
#[derive(Debug, PartialEq)]
pub enum KeyEffect {
    Action(&'static str),
    Quit,
}

/// The one key map, used by the window and by `press` commands.
pub fn key_effect(code: KeyCode) -> Option<KeyEffect> {
    match code {
        KeyCode::KeyR => Some(KeyEffect::Action("reverse")),
        KeyCode::KeyS => Some(KeyEffect::Action("spawn")),
        KeyCode::KeyD => Some(KeyEffect::Action("despawn")),
        KeyCode::Escape => Some(KeyEffect::Quit),
        _ => None,
    }
}

/// Key names accepted by `press`.
pub fn parse_key(name: &str) -> Result<KeyCode, String> {
    match name.to_ascii_uppercase().as_str() {
        "R" | "KEYR" => Ok(KeyCode::KeyR),
        "S" | "KEYS" => Ok(KeyCode::KeyS),
        "D" | "KEYD" => Ok(KeyCode::KeyD),
        "ESC" | "ESCAPE" => Ok(KeyCode::Escape),
        _ => Err(format!(
            "unknown key `{name}`. The sample uses R (reverse), S (spawn), D (despawn) and Escape (quit)."
        )),
    }
}

/// What a session produced, for the result file and `--record`.
pub struct Session {
    pub world: World,
    pub checkpoints: Vec<(u64, u64)>,
    /// Live inputs as `(frame, action)`, in the order they applied.
    pub live_inputs: Vec<(u64, String)>,
    pub divergence: Option<Divergence>,
    pub shots: Vec<Shot>,
}

pub struct Game<'a> {
    pub content: Content,
    pub world: World,
    schedule: Schedule,
    runner: Runner<'a>,
    pending: Vec<String>,
    live_inputs: Vec<(u64, String)>,
    pub paused: bool,
    pub quit: bool,
    limit: Option<u64>,
    divergence: Option<Divergence>,
    offscreen: Option<Offscreen>,
    shots: Vec<Shot>,
    /// How much of the world's sound log `new_sounds` has handed out.
    sounds_sent: usize,
}

impl<'a> Game<'a> {
    pub fn new(
        content: Content,
        world: World,
        limit: Option<u64>,
        inputs: &'a [(u64, String)],
        checkpoint_every: u64,
        expected: &'a [(u64, u64)],
        paused: bool,
    ) -> Self {
        Game {
            schedule: content.schedule(),
            content,
            world,
            runner: Runner::new(inputs, checkpoint_every, expected),
            pending: Vec::new(),
            live_inputs: Vec::new(),
            paused,
            quit: false,
            limit,
            divergence: None,
            offscreen: None,
            shots: Vec::new(),
            sounds_sent: 0,
        }
    }

    /// Sounds requested since the last call, to hand to a mixer.
    pub fn new_sounds(&mut self) -> Vec<noir_core::audio::PlaySound> {
        let log = noir_core::audio::log(&self.world);
        // A reload starts a new world and a new log.
        if log.len() < self.sounds_sent {
            self.sounds_sent = 0;
        }
        let fresh = log[self.sounds_sent..].to_vec();
        self.sounds_sent = log.len();
        fresh
    }

    /// True once the game has quit, diverged or reached its frame limit.
    pub fn done(&self) -> bool {
        self.quit
            || self.divergence.is_some()
            || self.limit.is_some_and(|n| self.world.frame() >= n)
    }

    /// Runs one frame with the queued live inputs.
    pub fn step(&mut self) {
        if self.done() {
            return;
        }
        let live = std::mem::take(&mut self.pending);
        let frame = self.world.frame();
        self.live_inputs
            .extend(live.iter().map(|a| (frame, a.clone())));
        if let Err(d) = self.runner.step(&mut self.world, &self.schedule, live) {
            self.divergence = Some(d);
        }
    }

    /// Reloads a scene file that changed on disk, keeping the frame count
    /// at zero again. Returns what happened, for the log; `None` when
    /// nothing changed.
    pub fn reload_if_changed(&mut self) -> Option<Result<String, String>> {
        let Content::Scene {
            path,
            modified: seen,
            ..
        } = &self.content
        else {
            return None;
        };
        let now = modified(path);
        if now == *seen {
            return None;
        }
        let path = path.clone();
        if let Content::Scene { modified, .. } = &mut self.content {
            *modified = now;
        }
        Some(
            read_scene(&path, self.world.seed()).map(|(content, world)| {
                self.content = content;
                self.world = world;
                path.display().to_string()
            }),
        )
    }

    /// Applies a key press; returns the action it queued, if any.
    pub fn key(&mut self, code: KeyCode) -> Option<KeyEffect> {
        let effect = key_effect(code)?;
        match &effect {
            KeyEffect::Action(a) => self.pending.push((*a).to_string()),
            KeyEffect::Quit => self.quit = true,
        }
        Some(effect)
    }

    pub fn into_session(self) -> Session {
        Session {
            world: self.world,
            checkpoints: self.runner.taken,
            live_inputs: self.live_inputs,
            divergence: self.divergence,
            shots: self.shots,
        }
    }

    /// Handles one control-channel request (a JSON object with `cmd`) and
    /// returns the JSON reply. Never panics on bad input.
    pub fn handle(&mut self, line: &str) -> Value {
        match self.command(line) {
            Ok(mut reply) => {
                reply["ok"] = json!(true);
                reply
            }
            Err(e) => json!({ "ok": false, "error": e, "frame": self.world.frame() }),
        }
    }

    fn command(&mut self, line: &str) -> Result<Value, String> {
        let req: Value = serde_json::from_str(line).map_err(|e| {
            format!(
                "request is not JSON ({e}). Send one object per line, e.g. {{\"cmd\":\"state\"}}."
            )
        })?;
        let cmd = req["cmd"]
            .as_str()
            .ok_or("request needs a string `cmd`, e.g. {\"cmd\":\"state\"}.")?;
        let frame = self.world.frame();
        match cmd {
            "press" => {
                let effect = if let Some(k) = req["key"].as_str() {
                    let code = parse_key(k)?;
                    self.key(code)
                        .ok_or_else(|| format!("key `{k}` does nothing in the sample."))?
                } else if let Some(a) = req["action"].as_str() {
                    self.queue(a)?
                } else {
                    return Err("`press` needs `key` (R, S, D, Escape) or `action`.".into());
                };
                Ok(match effect {
                    KeyEffect::Action(a) => json!({ "action": a, "frame": frame }),
                    KeyEffect::Quit => json!({ "quit": true, "frame": frame }),
                })
            }
            "spawn" | "despawn" => {
                self.queue(cmd)?;
                Ok(json!({ "action": cmd, "frame": frame }))
            }
            "step" => {
                if !self.paused {
                    return Err(
                        "the game is running; send {\"cmd\":\"pause\"} before `step`.".into(),
                    );
                }
                let n = match &req["frames"] {
                    Value::Null => 1,
                    v => v
                        .as_u64()
                        .ok_or("`frames` must be a non-negative integer.")?,
                };
                for _ in 0..n {
                    if self.done() {
                        break;
                    }
                    self.step();
                }
                self.status()
            }
            "pause" | "resume" => {
                self.paused = cmd == "pause";
                Ok(json!({ "paused": self.paused, "frame": frame }))
            }
            "state" => {
                let mut v = self.status()?;
                v["dump"] = json!(self.world.dump());
                Ok(v)
            }
            "query" => {
                let entities: Vec<Value> = match req["component"].as_str() {
                    Some("Position") => self
                        .world
                        .query::<Position>()
                        .into_iter()
                        .map(|(e, p)| json!({ "entity": e.to_string(), "x": p.x, "y": p.y }))
                        .collect(),
                    Some("Velocity") => self
                        .world
                        .query::<Velocity>()
                        .into_iter()
                        .map(|(e, v)| json!({ "entity": e.to_string(), "x": v.x, "y": v.y }))
                        .collect(),
                    _ => return Err("`query` needs `component`: Position or Velocity.".into()),
                };
                Ok(json!({ "frame": frame, "entities": entities }))
            }
            "screenshot" => {
                let path = req["path"]
                    .as_str()
                    .filter(|p| p.to_ascii_lowercase().ends_with(".png"))
                    .ok_or("`screenshot` needs a `path` ending in `.png`.")?;
                let shot = take_shot(
                    &mut self.offscreen,
                    &self.content,
                    &self.world,
                    Path::new(path),
                )
                .map_err(|(_, e)| e)?;
                let reply = json!({
                    "frame": shot.frame,
                    "path": path,
                    "width": SHOT_SIZE.0,
                    "height": SHOT_SIZE.1,
                    "pixel_hash": format!("{:016x}", shot.pixel_hash),
                });
                self.shots.push(shot);
                Ok(reply)
            }
            "result" => {
                let mut v = self.status()?;
                v["checkpoints"] = self
                    .runner
                    .taken
                    .iter()
                    .map(|(f, h)| json!({ "frame": f, "hash": format!("{h:016x}") }))
                    .collect();
                v["live_inputs"] = self
                    .live_inputs
                    .iter()
                    .map(|(f, a)| json!({ "frame": f, "action": a }))
                    .collect();
                Ok(v)
            }
            "quit" => {
                self.quit = true;
                Ok(json!({ "quit": true, "frame": frame }))
            }
            other => Err(format!(
                "unknown cmd `{other}`. Known: press, spawn, despawn, step, pause, resume, \
                 state, query, screenshot, result, quit."
            )),
        }
    }

    fn queue(&mut self, action: &str) -> Result<KeyEffect, String> {
        let actions = self.content.actions();
        let known = actions.iter().find(|a| **a == action).ok_or_else(|| {
            format!(
                "unknown action `{action}`. This game understands: {}.",
                list(actions)
            )
        })?;
        self.pending.push((*known).to_string());
        Ok(KeyEffect::Action(known))
    }

    fn status(&self) -> Result<Value, String> {
        let mut v = json!({
            "frame": self.world.frame(),
            "hash": format!("{:016x}", self.world.state_hash()),
            "paused": self.paused,
            "entities": self.world.len(),
        });
        if let Some(d) = &self.divergence {
            v["diverged_at"] = json!(d.frame);
        }
        Ok(v)
    }
}

pub fn list(actions: &[&str]) -> String {
    if actions.is_empty() {
        "nothing yet".into()
    } else {
        actions.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Game<'static> {
        Game::new(Content::Sample, sample::world(42), None, &[], 60, &[], true)
    }

    #[test]
    fn press_lands_on_the_next_frame_and_is_recorded() {
        let mut g = game();
        g.handle(r#"{"cmd":"step","frames":100}"#);
        let r = g.handle(r#"{"cmd":"press","key":"r"}"#);
        assert_eq!(r["action"], "reverse");
        assert_eq!(r["frame"], 100);
        g.handle(r#"{"cmd":"step","frames":20}"#);
        assert_eq!(
            g.into_session().live_inputs,
            vec![(100, "reverse".to_string())]
        );
    }

    #[test]
    fn keys_and_press_share_one_map() {
        assert_eq!(
            key_effect(parse_key("escape").unwrap()),
            Some(KeyEffect::Quit)
        );
        assert_eq!(
            key_effect(parse_key("S").unwrap()),
            Some(KeyEffect::Action("spawn"))
        );
        assert!(parse_key("Q").unwrap_err().contains("R (reverse)"));
    }

    #[test]
    fn bad_requests_get_errors_not_panics() {
        let mut g = game();
        for bad in [
            "nope",
            "{}",
            r#"{"cmd":"fly"}"#,
            r#"{"cmd":"press"}"#,
            r#"{"cmd":"step","frames":-1}"#,
            r#"{"cmd":"query","component":"Mass"}"#,
            r#"{"cmd":"screenshot","path":"a.jpg"}"#,
            r#"{"cmd":"press","action":"jump"}"#,
        ] {
            assert_eq!(g.handle(bad)["ok"], false, "{bad}");
        }
        g.handle(r#"{"cmd":"resume"}"#);
        assert!(
            g.handle(r#"{"cmd":"step"}"#)["error"]
                .as_str()
                .unwrap()
                .contains("pause")
        );
    }
}
