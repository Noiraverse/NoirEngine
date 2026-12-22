<p align="center"><img src="assets/logo/noirengine_logo.png" alt="NoirEngine logo: a crescent moon with gear teeth and a cat sitting on it" width="544"></p>

# NoirEngine

An open-source, AI-first Rust game engine for 2D and 3D games. It has no editor: an AI agent writes the game as plain text scenes and Rust code, runs it headless, checks it with replays and state hashes, and exports it for desktop, web and Android.

**Status:** early development. The API will change.

| Exam score | Games | Platforms |
|---|---|---|
| **[96 / 97](docs/exam.md)** at v0.0.130 | 11 playable, 8 in 2D and 3 in 3D | Windows, web, Android; Linux and macOS tested in CI without a window |

Known problems are listed in [docs/known-issues.md](docs/known-issues.md). The exam's [full scorecard](docs/guide.md#the-exam) shows what passes in each area.

## Games

Each game has a recorded play-through that `noir exam` replays and checks against saved screenshots.

| | | | |
|---|---|---|---|
| ![Pong](docs/images/pong.png) Pong | ![Breakout](docs/images/breakout.png) Breakout | ![Flappy](docs/images/flappy.png) Flappy | ![Runner](docs/images/runner.png) Runner |
| ![Swarm](docs/images/invaders.png) Swarm | ![Crossing](docs/images/frogger.png) Crossing | ![Drift](docs/images/asteroids.png) Drift | ![Climb](docs/images/platformer.png) Climb |
| ![Block Hop](docs/images/platformer_3d.png) Block Hop (3D) | ![Loop](docs/images/kart.png) Loop (3D) | ![Ring](docs/images/arena.png) Ring (3D) | |

## How it compares

The same tests ran in six engines on one PC. NoirEngine is the orange bar; the best result is on top.

![Sprites held at 60 fps](docs/bench/charts/sprites.svg)

![Physics step, 500-ball pit](docs/bench/charts/physics_ball_pit.svg)

![Memory during the sprite test](docs/bench/charts/ram.svg)

![Game start to first frame](docs/bench/charts/first_frame.svg)

![Windows export size](docs/bench/charts/export_size.svg)

![Rebuild after a one-line change](docs/bench/charts/incremental_build.svg)

↓ lower is better, ↑ higher is better, **★** best in the row.

| | NoirEngine | Godot 4.8 | Bevy 0.20 | Fyrox 1.0 | Unity 6.7 | Unreal 5.9 |
|---|---|---|---|---|---|---|
| Sprites at 60 fps ↑ | **313,125 ★** | 36,500 | 81,000 | 3,312 | 32,000 | 73,000 |
| Physics step, ball pit ↓ | **0.35 ms ★** | 2.7 ms | 2.3 ms | not run | 1.42 ms | not timed alone |
| Start to first frame ↓ | **0.55 s ★** | 1.5 s | 1.2 s | 0.7 s | 1.7 s | 3.6 s |
| Memory ↓ | **148 MB ★** | 469 MB | 779 MB | 260 MB | 1,025 MB | 1,172 MB |
| Windows export ↓ | **17.1 MB ★** | 99.7 MB | 84 MB | 43.9 MB | 91.6 MB | 444 MB |
| Cold build ↓ | 116 s | no build | 489 s | 250 s | **6.9 s ★** | 96 s |
| Rebuild after a change ↓ | 2.8 s | no build | 11.6 s | 6.9 s | **1.6 s ★** | 9.9 s |

NoirEngine is lean at runtime: the most sprites at 60 fps (about 3.9 times Bevy, the next best), least memory, quickest start, smallest export and the fastest physics step. It is slow to build from scratch, because each game compiles the engine from source, and Unity rebuilds a script faster. [The full comparison](docs/engine-comparison.md) has twelve charts, the physics stability results and how everything was measured.


### Features

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| 2D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| 3D physics | 🟡 | ✅ | 🧩 | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |
| Switch levels while playing | ❌ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Web games | 🟡 | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Official MCP server | ✅ | ❌ | ❌ | ❌ | 🟡 | 🟡 | ✅ | ❌ | 🟡 |
| Checked replays | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |

✅ built in, 🟡 partly, 🧩 community add-on, ❌ no. [All the feature tables](docs/feature-comparison.md) cover 2D, 3D, platforms and tools.

## How it works

```mermaid
flowchart LR
    A[AI agent] -->|MCP or JSON over TCP| B[noir CLI]
    A -->|writes| C[Scene files<br/>and Rust game code]
    B --> D[Engine crates<br/>ECS, physics, audio, render]
    C --> D
    D --> E[Desktop]
    D --> F[Web]
    D --> G[Android]
    B -->|replays, state hashes,<br/>screenshots, exam| A
```

A game is a folder: a text `main.scene` plus, if it needs one, a small Rust crate with its own systems. Every run is deterministic, so the same seed and inputs give the same state hash on every machine. The agent checks its work with headless runs, replays and screenshots instead of looking at a window.

## Quick start

You need Git and a recent stable [Rust toolchain](https://rustup.rs). On Windows, Rust also needs the Visual Studio C++ build tools, which its installer offers to set up. On Linux, install the sound and gamepad libraries first, or the build fails; the first line below does it on Debian or Ubuntu.

```sh
sudo apt install pkg-config libasound2-dev libudev-dev   # Debian or Ubuntu only
git clone https://github.com/kynthesis/NoirEngine
cd NoirEngine
cargo install --locked --path crates/noir_cli   # keep this folder: games build against it

noir run             # the built-in sample in a window
noir new mygame      # a new game folder
cargo run --release --manifest-path mygame/Cargo.toml -- run   # play it with its code
noir export mygame   # mygame/dist, ready to zip
```

A scene is plain text that a person or an agent can read, write and diff:

```text
noir-scene 1
view 320 180
clear #101018

[ball]
Position x=160 y=90
Velocity x=70 y=45
Sprite w=6 h=6 color=#f2d16b
```

## Documentation

- [Guide](docs/guide.md): running games, scenes, screenshots, replays, the control channel, MCP, web and Android builds, and the repo layout
- [API for agents](docs/api.md), with [2D](docs/api-2d.md), [3D](docs/api-3d.md) and [input](docs/api-input.md)
- [The exam](docs/exam.md): every check and its pass bar
- [Engine comparison](docs/engine-comparison.md) and [what a game costs an agent](docs/agent-cost.md)
- [Known issues](docs/known-issues.md), the [roadmap](docs/roadmap.md) and the [changelog](CHANGELOG.md)

## License

Apache License, Version 2.0. Unless you explicitly state otherwise, any contribution you submit is licensed under the same terms, without any additional terms. Third-party crates and their licenses are listed in `THIRD-PARTY-NOTICES.md`.
