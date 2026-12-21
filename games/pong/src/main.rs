//! pong: a NoirEngine game.
//!
//! `cargo run --release -- run` plays it in a window. Every noir command
//! works on this binary too: `-- run --headless`, `-- exam`, `-- mcp`.

use noir_core::World;
use noir_core::input::Input;

fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .system("hello", hello)
        .run()
}

/// Plays a blip each time `jump` (Space) is pressed.
fn hello(world: &mut World) {
    if world.resource::<Input>().is_some_and(|i| i.pressed("jump")) {
        noir_core::audio::play(world, "blip", 0.5, 0.0);
    }
}
