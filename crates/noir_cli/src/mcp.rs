//! `noir mcp`: an MCP server on stdio, so AI agents can launch a game and
//! drive it through tools. Each tool forwards to the game's control channel.
//!
//! Messages are newline-delimited JSON-RPC 2.0, as MCP's stdio transport
//! specifies. Logs never go to stdout, which belongs to the protocol.

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

/// MCP versions this server can speak; it answers with the client's
/// version when listed, else the newest.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const REPLY_TIMEOUT: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 120_000 });

struct Conn {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    child: Option<Child>,
    /// Replies that hadn't come when their request timed out. They arrive before
    /// the next request's own reply (CODE-7).
    late: u32,
    /// The start of a reply whose end hadn't come yet.
    partial: Vec<u8>,
}

#[derive(Default)]
struct Mcp {
    conn: Option<Conn>,
    shots: u32,
}

pub fn serve() -> ExitCode {
    let mut mcp = Mcp::default();
    let mut out = io::stdout().lock();
    // Bytes, not `lines()`, so text that isn't UTF-8 gets an answer too.
    for line in io::stdin().lock().split(b'\n') {
        let Ok(line) = line else { break };
        let reply = mcp.answer(&line);
        if let Some(r) = reply
            && (writeln!(out, "{r}").is_err() || out.flush().is_err())
        {
            break;
        }
    }
    mcp.disconnect();
    ExitCode::SUCCESS
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn text(s: impl Into<String>) -> Value {
    json!({ "type": "text", "text": s.into() })
}

impl Mcp {
    /// Answers one line: a message, or a batch of them in an array, which
    /// MCP 2025-03-26 allows.
    fn answer(&mut self, line: &[u8]) -> Option<Value> {
        if line.trim_ascii().is_empty() {
            return None;
        }
        match serde_json::from_slice::<Value>(line) {
            Ok(Value::Array(batch)) if !batch.is_empty() => {
                let replies: Vec<Value> = batch.iter().filter_map(|m| self.handle(m)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(msg) => self.handle(&msg),
            Err(e) => Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        }
    }

    /// Answers one JSON-RPC message; notifications get no answer.
    fn handle(&mut self, msg: &Value) -> Option<Value> {
        if !msg.is_object() {
            return Some(error(
                Value::Null,
                -32600,
                "a request must be a JSON object.",
            ));
        }
        let id = msg.get("id")?.clone();
        let params = &msg["params"];
        let result = match msg["method"].as_str().unwrap_or("") {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = VERSIONS
                    .iter()
                    .find(|v| **v == asked)
                    .unwrap_or(&VERSIONS[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": {
                        "name": "noir",
                        "title": "NoirEngine",
                        "version": env!("CARGO_PKG_VERSION"),
                        "icons": [{
                            "src": format!("data:image/png;base64,{}", base64(crate::ICON_PNG)),
                            "mimeType": "image/png",
                            "sizes": ["96x96"],
                        }],
                    },
                    "instructions": "Launch a NoirEngine game with noir_launch, then drive it: \
                        headless games move only on noir_step. Inputs land on the frame each \
                        reply names and are recorded. Call noir_quit when done.",
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tools() }),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                match self.call(name, &args) {
                    Ok(content) => json!({ "content": content, "isError": false }),
                    Err(e) => json!({ "content": [text(e)], "isError": true }),
                }
            }
            other => return Some(error(id, -32601, &format!("method not found: {other}"))),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Vec<Value>, String> {
        let forward = |cmd: &str| {
            let mut req = args.clone();
            if !req.is_object() {
                req = json!({});
            }
            req["cmd"] = json!(cmd);
            req
        };
        let req = match name {
            "noir_launch" => return self.launch(args),
            "noir_connect" => {
                let addr = args["addr"]
                    .as_str()
                    .ok_or("`addr` is required, e.g. 127.0.0.1:7777.")?;
                self.connect(addr, None)?;
                return Ok(vec![text(format!("connected to {addr}"))]);
            }
            "noir_screenshot" => {
                if args["path"].is_null() {
                    self.shots += 1;
                    let name = format!("noir-mcp-{}-{}.png", std::process::id(), self.shots);
                    json!({ "cmd": "screenshot", "path": name, "debug": args["debug"] })
                } else {
                    forward("screenshot")
                }
            }
            "noir_quit" => {
                // A game that already ended has no reply, but it must still be let go (TOOLS-1).
                let reply = self
                    .request(&json!({ "cmd": "quit" }))
                    .map_or_else(|e| e, |r| r.to_string());
                let code = self.disconnect();
                return Ok(vec![text(format!(
                    "{reply}\ngame exited with code {}",
                    code.map_or("unknown".into(), |c| c.to_string())
                ))]);
            }
            "noir_press" => forward("press"),
            "noir_hold" => forward("hold"),
            "noir_release" => forward("release"),
            "noir_pointer" => forward("pointer"),
            "noir_look" => forward("look"),
            "noir_type" => forward("type"),
            "noir_touch" => forward("touch"),
            "noir_profile" => forward("profile"),
            "noir_step" => forward("step"),
            "noir_pause" => forward("pause"),
            "noir_resume" => forward("resume"),
            "noir_state" => forward("state"),
            "noir_query" => forward("query"),
            "noir_spawn" => forward("spawn"),
            "noir_despawn" => forward("despawn"),
            "noir_result" => forward("result"),
            other => return Err(format!("unknown tool `{other}`; see tools/list.")),
        };
        let reply = self.request(&req)?;
        if reply["ok"] != json!(true) {
            return Err(reply["error"]
                .as_str()
                .unwrap_or("request failed")
                .to_string());
        }
        let mut content = vec![text(reply.to_string())];
        if name == "noir_screenshot"
            && let Some(path) = reply["path"].as_str()
        {
            let png =
                std::fs::read(path).map_err(|e| format!("cannot read screenshot `{path}`: {e}"))?;
            content.insert(
                0,
                json!({ "type": "image", "data": base64(&png), "mimeType": "image/png" }),
            );
        }
        Ok(content)
    }

    fn launch(&mut self, args: &Value) -> Result<Vec<Value>, String> {
        // A launched game that has since exited by itself no longer counts (TOOLS-1).
        let exited = self.conn.as_mut().is_some_and(|c| {
            c.child
                .as_mut()
                .is_some_and(|ch| matches!(ch.try_wait(), Ok(Some(_))))
        });
        if exited {
            self.disconnect();
        }
        if self.conn.is_some() {
            return Err("a game is already running; call noir_quit first.".into());
        }
        let exe =
            std::env::current_exe().map_err(|e| format!("cannot find the noir binary: {e}"))?;
        let mut cmd = Command::new(exe);
        cmd.args(["run", "--control", "127.0.0.1:0"]);
        if args["headless"].as_bool().unwrap_or(true) {
            cmd.arg("--headless");
        }
        for (key, flag) in [
            ("seed", "--seed"),
            ("scene", "--scene"),
            ("replay", "--replay"),
            ("record", "--record"),
            ("result", "--result"),
        ] {
            match &args[key] {
                Value::Null => {}
                Value::String(s) => {
                    if key != "seed" {
                        inside_cwd(s)?;
                    }
                    cmd.args([flag, s]);
                }
                v => {
                    cmd.args([flag, &v.to_string()]);
                }
            }
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start the game: {e}"))?;
        // The game logs its bound address as the `control` event on stderr.
        let mut stderr = BufReader::new(child.stderr.take().expect("piped"));
        let mut seen = String::new();
        let addr = loop {
            let mut line = String::new();
            if stderr.read_line(&mut line).unwrap_or(0) == 0 {
                let _ = child.wait();
                return Err(format!("the game exited before it was ready:\n{seen}"));
            }
            if let Ok(v) = serde_json::from_str::<Value>(&line)
                && v["event"] == "control"
                && let Some(a) = v["addr"].as_str()
            {
                break a.to_string();
            }
            seen += &line;
        };
        // Keep draining logs so the game never blocks on a full pipe.
        std::thread::spawn(move || for _ in stderr.lines() {});
        self.connect(&addr, Some(child))?;
        Ok(vec![text(json!({ "ok": true, "addr": addr }).to_string())])
    }

    fn connect(&mut self, addr: &str, child: Option<Child>) -> Result<(), String> {
        crate::control::parse_addr(addr)?;
        let stream =
            TcpStream::connect(addr).map_err(|e| format!("cannot connect to {addr}: {e}"))?;
        stream
            .set_read_timeout(Some(REPLY_TIMEOUT))
            .map_err(|e| e.to_string())?;
        let writer = stream.try_clone().map_err(|e| e.to_string())?;
        self.disconnect();
        self.conn = Some(Conn {
            reader: BufReader::new(stream),
            writer,
            child,
            late: 0,
            partial: Vec::new(),
        });
        Ok(())
    }

    fn request(&mut self, req: &Value) -> Result<Value, String> {
        // First the replies to requests that timed out, so none is taken for this one's.
        while self.conn.as_ref().is_some_and(|c| c.late > 0) {
            self.read_reply()
                .map_err(|e| format!("still waiting for an earlier request: {e}"))?;
            if let Some(c) = self.conn.as_mut() {
                c.late -= 1;
            }
        }
        let conn = self
            .conn
            .as_mut()
            .ok_or("no game is running; call noir_launch (or noir_connect) first.")?;
        // In one write, as control.rs does, so the end of the line isn't held back.
        if let Err(e) = conn.writer.write_all(format!("{req}\n").as_bytes()) {
            self.disconnect();
            return Err(format!("lost the game: {e}"));
        }
        let reply = self.read_reply();
        if let (Err(_), Some(c)) = (&reply, self.conn.as_mut()) {
            c.late += 1;
        }
        serde_json::from_slice(&reply?).map_err(|e| format!("bad reply from the game: {e}"))
    }

    /// The game's next reply. After an error the connection is gone, unless
    /// the reply was only slow: then it can still come.
    fn read_reply(&mut self) -> Result<Vec<u8>, String> {
        let conn = self.conn.as_mut().ok_or("no game is running.")?;
        match conn.reader.read_until(b'\n', &mut conn.partial) {
            Ok(_) if conn.partial.ends_with(b"\n") => Ok(std::mem::take(&mut conn.partial)),
            Ok(_) => {
                // A dead connection would block every later launch (TOOLS-1).
                self.disconnect();
                Err("the game closed the connection.".into())
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Err(format!(
                    "no reply from the game in {} seconds.",
                    REPLY_TIMEOUT.as_secs()
                ))
            }
            Err(e) => {
                self.disconnect();
                Err(format!("lost the game: {e}"))
            }
        }
    }

    /// Drops the connection and waits for a launched game to exit (after a
    /// short grace period, it is killed). Returns its exit code.
    fn disconnect(&mut self) -> Option<i32> {
        let mut conn = self.conn.take()?;
        let mut child = conn.child.take()?;
        drop(conn);
        for _ in 0..100 {
            if let Ok(Some(status)) = child.try_wait() {
                return status.code();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        child.wait().ok().and_then(|s| s.code())
    }
}

fn tools() -> Vec<Value> {
    let none = json!({ "type": "object", "properties": {} });
    let tool = |name: &str, description: &str, schema: &Value| json!({ "name": name, "description": description, "inputSchema": schema });
    vec![
        tool(
            "noir_launch",
            "Start the sample game with a control channel. Headless (the default) runs only when stepped; headless=false opens a real window that runs in real time.",
            &json!({
                "type": "object",
                "properties": {
                    "headless": { "type": "boolean", "description": "Run without a window (default true)." },
                    "seed": { "type": "integer", "minimum": 0 },
                    "scene": { "type": "string", "description": "Scene file, or a folder with main.scene, to play instead of the sample." },
                    "replay": { "type": "string", "description": "Replay file whose inputs to feed and checkpoints to check." },
                    "record": { "type": "string", "description": "Save a replay of the session here when it ends." },
                    "result": { "type": "string", "description": "Where the game writes its result JSON." }
                }
            }),
        ),
        tool(
            "noir_connect",
            "Connect to a game already started with `noir run --control ADDR`.",
            &json!({
                "type": "object", "properties": { "addr": { "type": "string" } }, "required": ["addr"]
            }),
        ),
        tool(
            "noir_press",
            "Tap a key (such as Space, Left, W, R or Escape) or an action the game binds: down on the frame the reply names, up on the next. Or press a menu button by the id it has in the scene. Recorded in replays.",
            &json!({
                "type": "object",
                "properties": { "key": { "type": "string" }, "action": { "type": "string" }, "button": { "type": "string" } }
            }),
        ),
        tool(
            "noir_hold",
            "Start holding a key or action until noir_release. Scenes only; the sample's keys are taps.",
            &json!({
                "type": "object",
                "properties": { "key": { "type": "string" }, "action": { "type": "string" } }
            }),
        ),
        tool(
            "noir_release",
            "Stop holding a key or action.",
            &json!({
                "type": "object",
                "properties": { "key": { "type": "string" }, "action": { "type": "string" } }
            }),
        ),
        tool(
            "noir_pointer",
            "Move the mouse to world position x, y. Scenes only.",
            &json!({
                "type": "object",
                "properties": { "x": { "type": "number" }, "y": { "type": "number" } },
                "required": ["x", "y"]
            }),
        ),
        tool(
            "noir_look",
            "Move the mouse by x dots to the right and y down, in a game that holds it to look around.",
            &json!({
                "type": "object",
                "properties": { "x": { "type": "number" }, "y": { "type": "number" } },
                "required": ["x", "y"]
            }),
        ),
        tool(
            "noir_type",
            "Type text into the `Field` that has the focus. \\b is Backspace. Press Enter with noir_press.",
            &json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"]
            }),
        ),
        tool(
            "noir_touch",
            "Put a finger on the screen, slide it or lift it, in pixels of a 640x360 screenshot. The game's touch controls show in screenshots after the first touch. Scenes only.",
            &json!({
                "type": "object",
                "properties": {
                    "phase": { "enum": ["start", "move", "end"] },
                    "x": { "type": "number" }, "y": { "type": "number" },
                    "finger": { "type": "integer", "minimum": 0 }
                },
                "required": ["phase", "x", "y"]
            }),
        ),
        tool(
            "noir_profile",
            "How long each system takes, slowest first. The first call starts the timing; call it again after some frames. `restart` starts over after answering.",
            &json!({ "type": "object", "properties": { "restart": { "type": "boolean" } } }),
        ),
        tool(
            "noir_step",
            "Run N fixed 60 Hz frames (default 1). The game must be paused; headless games always are.",
            &json!({
                "type": "object", "properties": {
                    "frames": { "type": "integer", "minimum": 0 },
                    "watch": {
                        "type": "array", "items": { "type": "string" },
                        "description": "What the reply shows after the last frame: `ball` for a thing's position and velocity in 2D, `ball.Transform` for all fields of a component."
                    }
                }
            }),
        ),
        tool("noir_pause", "Pause a windowed game.", &none),
        tool("noir_resume", "Resume a paused windowed game.", &none),
        tool(
            "noir_state",
            "Frame, state hash, entity count and the full world dump.",
            &none,
        ),
        tool(
            "noir_query",
            "List the entities that have a component, such as Position, Text or a game's own, with its fields and each entity's scene id.",
            &json!({
                "type": "object", "properties": { "component": { "type": "string" } }, "required": ["component"]
            }),
        ),
        tool(
            "noir_spawn",
            "Queue a spawn for the next frame (recorded like a key press).",
            &none,
        ),
        tool(
            "noir_despawn",
            "Queue a despawn for the next frame (recorded like a key press).",
            &none,
        ),
        tool(
            "noir_screenshot",
            "Render the current state to a 640x360 PNG and return it as an image.",
            &json!({
                "type": "object", "properties": { "path": { "type": "string", "description": "A file name for the PNG, such as shot.png. It goes in the game's own temp folder, and the reply gives the full path." },
                    "debug": { "type": "boolean", "description": "Draw outlines of the colliders and the names of things over the picture." } }
            }),
        ),
        tool(
            "noir_result",
            "Frame, hash, checkpoints and the live inputs so far.",
            &none,
        ),
        tool(
            "noir_quit",
            "End the game. It writes its result file (and recording, if asked) and exits.",
            &none,
        ),
    ]
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Keeps a path an agent passes inside the folder `noir mcp` runs in (SEC-3).
/// The agent may be following text from a scene or a web page, so its tool
/// calls must not read or write files anywhere else on the machine.
fn inside_cwd(path: &str) -> Result<(), String> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return noir_core::scene::inside_folder(path);
    }
    let cwd = std::env::current_dir().and_then(std::fs::canonicalize);
    // A file to be written may not exist yet, so its folder is checked.
    let real = std::fs::canonicalize(p).or_else(|_| {
        p.parent()
            .map_or(Err(io::ErrorKind::NotFound.into()), std::fs::canonicalize)
    });
    match (cwd, real) {
        (Ok(cwd), Ok(real)) if real.starts_with(&cwd) => Ok(()),
        _ => Err(format!(
            "`{path}` is outside the folder `noir mcp` runs in, so it can't be read or written. Start `noir mcp` in the game's folder (or a folder above it) and pass a path inside it."
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        for (raw, enc) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(raw.as_bytes()), enc);
        }
    }

    #[test]
    fn a_late_reply_is_not_taken_for_the_next_one() {
        // CODE-7: after a timeout every answer was the one before it.
        let game = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = game.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = game.accept().unwrap();
            let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
            lines.next();
            // Half the reply comes in time and half after the timeout.
            s.write_all(b"{\"n\":").unwrap();
            std::thread::sleep(REPLY_TIMEOUT * 3 / 2);
            s.write_all(b"1}\n").unwrap();
            lines.next();
            s.write_all(b"{\"n\":2}\n").unwrap();
        });
        let mut m = Mcp::default();
        m.connect(&addr, None).unwrap();
        assert!(m.request(&json!({})).unwrap_err().contains("no reply"));
        assert_eq!(m.request(&json!({})).unwrap()["n"], 2);
        server.join().unwrap();
    }

    #[test]
    fn batches_and_bad_bytes_are_answered() {
        // TOOLS-13: a batch got no answer, and a bad byte ended the server.
        let mut m = Mcp::default();
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let note = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let r = m
            .answer(format!("[{ping},{note},{ping}]").as_bytes())
            .unwrap();
        assert_eq!(r.as_array().unwrap().len(), 2);
        assert!(m.answer(format!("[{note}]").as_bytes()).is_none());
        let code = |r: Option<Value>| r.unwrap()["error"]["code"].as_i64();
        assert_eq!(code(m.answer(b"{\"id\":8,\"x\":\"\xe9\"}")), Some(-32700));
        assert_eq!(code(m.answer(b"[]")), Some(-32600));
        assert!(m.answer(b"  \r").is_none());
    }

    #[test]
    fn tool_paths_stay_in_the_working_folder() {
        assert!(inside_cwd("games/pong").is_ok());
        assert!(inside_cwd("../secret.scene").is_err());
        let here = std::env::current_dir().unwrap();
        assert!(inside_cwd(here.join("out.json").to_str().unwrap()).is_ok());
        let outside = here.parent().unwrap().join("x.json");
        assert!(inside_cwd(outside.to_str().unwrap()).is_err());
        let mut m = Mcp::default();
        let err = m
            .launch(&json!({ "record": outside.to_str().unwrap() }))
            .unwrap_err();
        assert!(err.contains("outside the folder"), "{err}");
    }

    #[test]
    fn handshake_and_tool_list() {
        let mut m = Mcp::default();
        let init = m
            .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }))
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(
            m.handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
                .is_none()
        );
        let list = m
            .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .unwrap();
        assert!(
            list["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "noir_press")
        );
        let err = m
            .handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "nope" }))
            .unwrap();
        assert_eq!(err["error"]["code"], -32601);
        let call = m
            .handle(&json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "noir_state" } }))
            .unwrap();
        assert_eq!(call["result"]["isError"], true);
    }
}
