<p align="center"><img src="assets/logo/noirengine_logo.png" alt="NoirEngine logo: a crescent moon with gear teeth and a cat sitting on it" width="544"></p>

# NoirEngine

An open-source, AI-first Rust game engine for 2D and 3D games. It has no editor: an AI agent writes the game as plain text scenes and Rust code, runs it headless, checks it with replays and state hashes, and exports it for desktop, web and Android.

**Status:** early development. The API will change.

| Our own tests | Games | Platforms |
|---|---|---|
| [95 of 97](docs/exam.md) passed at v0.0.144 | 11 playable, 8 in 2D and 3 in 3D | Windows and Linux on x64, and the web for games; Macs, ARM and Android are paused |

Known problems are listed in [docs/known-issues.md](docs/known-issues.md). The exam's [full scorecard](docs/guide.md#the-exam) shows what passes in each area.

## Games

### Sample games

Each game has a recorded play-through that `noir exam` replays and checks against saved screenshots. All eleven are there twice: in Rust in `games/`, and in [Noira](docs/noira.md) in `examples/`.

| | | | |
|---|---|---|---|
| ![Pong](docs/images/pong.png) Pong | ![Breakout](docs/images/breakout.png) Breakout | ![Flappy](docs/images/flappy.png) Flappy | ![Runner](docs/images/runner.png) Runner |
| ![Swarm](docs/images/invaders.png) Swarm | ![Crossing](docs/images/frogger.png) Crossing | ![Drift](docs/images/asteroids.png) Drift | ![Climb](docs/images/platformer.png) Climb |
| ![Block Hop](docs/images/platformer_3d.png) Block Hop (3D) | ![Loop](docs/images/kart.png) Loop (3D) | ![Ring](docs/images/arena.png) Ring (3D) | |

### Built by AI agents

Twelve AI agents each got this repo and a short description of a game. All twelve delivered one that works, with a recorded win that replays correctly. There are six games, each built twice.

<table>
<tr>
<td align="center"><img src="docs/images/agents/blocks-1.png" width="200" alt="Blocks, version 1: falling blocks in a tall well"><br>Blocks 1</td>
<td align="center"><img src="docs/images/agents/blocks-2.png" width="200" alt="Blocks, version 2: falling blocks in a tall well"><br>Blocks 2</td>
<td align="center"><img src="docs/images/agents/lander-1.png" width="200" alt="Lander, version 1: a lander coming down over rough ground"><br>Lander 1</td>
<td align="center"><img src="docs/images/agents/lander-2.png" width="200" alt="Lander, version 2: a lander coming down over rough ground"><br>Lander 2</td>
</tr>
<tr>
<td align="center"><img src="docs/images/agents/marble-1.png" width="200" alt="Marble 3D, version 1: a ball rolling after coins on a 3D platform"><br>Marble 3D 1</td>
<td align="center"><img src="docs/images/agents/marble-2.png" width="200" alt="Marble 3D, version 2: a ball rolling after coins on a 3D platform"><br>Marble 3D 2</td>
<td align="center"><img src="docs/images/agents/mines-1.png" width="200" alt="Mines, version 1: a minefield grid with numbers and flags"><br>Mines 1</td>
<td align="center"><img src="docs/images/agents/mines-2.png" width="200" alt="Mines, version 2: a minefield grid with numbers and flags"><br>Mines 2</td>
</tr>
<tr>
<td align="center"><img src="docs/images/agents/snake-1.png" width="200" alt="Snake, version 1: a snake about to eat"><br>Snake 1</td>
<td align="center"><img src="docs/images/agents/snake-2.png" width="200" alt="Snake, version 2: a snake about to eat"><br>Snake 2</td>
<td align="center"><img src="docs/images/agents/boxes-1.png" width="200" alt="Sokoban, version 1: a worker pushing boxes onto targets"><br>Sokoban 1</td>
<td align="center"><img src="docs/images/agents/boxes-2.png" width="200" alt="Sokoban, version 2: a worker pushing boxes onto targets"><br>Sokoban 2</td>
</tr>
</table>

### On Android

Android is paused for now, so this may not hold for the newest version. The sample games also run on an Android phone, at 60 fps and with the same results as on a PC. Touch controls show from the start, but have only been tried in the emulator so far. Games made for a wide screen don't have a proper upright layout yet.

<table>
<tr>
<td align="center"><img src="docs/images/phone/pong.png" width="125" alt="Pong on an Android phone"><br>Pong</td>
<td align="center"><img src="docs/images/phone/breakout.png" width="125" alt="Breakout on an Android phone"><br>Breakout</td>
<td align="center"><img src="docs/images/phone/flappy.png" width="125" alt="Flappy on an Android phone"><br>Flappy</td>
<td align="center"><img src="docs/images/phone/runner.png" width="125" alt="Runner on an Android phone"><br>Runner</td>
<td align="center"><img src="docs/images/phone/swarm.png" width="125" alt="Swarm on an Android phone"><br>Swarm</td>
<td align="center"><img src="docs/images/phone/crossing.png" width="125" alt="Crossing on an Android phone"><br>Crossing</td>
</tr>
<tr>
<td align="center"><img src="docs/images/phone/drift.png" width="125" alt="Drift on an Android phone"><br>Drift</td>
<td align="center"><img src="docs/images/phone/climb.png" width="125" alt="Climb on an Android phone"><br>Climb</td>
<td align="center"><img src="docs/images/phone/block-hop.png" width="125" alt="Block Hop on an Android phone"><br>Block Hop</td>
<td align="center"><img src="docs/images/phone/loop.png" width="125" alt="Loop on an Android phone"><br>Loop</td>
<td align="center"><img src="docs/images/phone/ring.png" width="125" alt="Ring on an Android phone"><br>Ring</td>
</tr>
</table>

## How it compares

The same tests ran in six engines on one PC, on 21 and 22 December 2026. NoirEngine was at v0.0.99, or v0.0.107 for the sprites, and hasn't been measured there again since. It is the orange bar and the best result is on top. The badge on each chart says which way wins: ↑ higher is better, or ↓ lower is better. The best result has a gold band where the engines were measured alike.

![Sprites held at 60 fps](docs/bench/charts/sprites.svg)

![Physics step, 500-ball pit](docs/bench/charts/physics_ball_pit.svg)

![Memory during the sprite test](docs/bench/charts/ram.svg)

![Game start to first frame](docs/bench/charts/first_frame.svg)

![Windows export size](docs/bench/charts/export_size.svg)

![Rebuild after a one-line change](docs/bench/charts/incremental_build.svg)

The **Better** column says which way wins: ↑ higher numbers or ↓ lower ones. **★** marks the best in each row.

| | Better | NoirEngine | Godot 4.8 | Bevy 0.20 | Fyrox 1.0 | Unity 6.7 | Unreal 5.9 |
|---|---|---|---|---|---|---|---|
| Sprites at 60 fps, tuned here\* | ↑ Higher | 313,125 | 36,500 | 81,000 | 3,312 | 32,000 | 73,000 |
| Physics step, ball pit\* | ↓ Lower | 0.35 ms | 2.7 ms | 2.3 ms | not run | 1.42 ms | not timed alone |
| Start to first frame | ↓ Lower | **0.55 s ★** | 1.5 s | 1.2 s | 0.7 s | 1.7 s | 3.6 s |
| Memory | ↓ Lower | **148 MB ★** | 469 MB | 779 MB | 260 MB | 1,025 MB | 1,172 MB |
| Windows export | ↓ Lower | **17.1 MB ★** | 99.7 MB | 84 MB | 43.9 MB | 91.6 MB | 444 MB |
| Cold build, game in Rust | ↓ Lower | 116 s | no build | 489 s | 250 s | **6.9 s ★** | 96 s |
| Rebuild after a change, game in Rust | ↓ Lower | 2.8 s | no build | 11.6 s | 6.9 s | **1.6 s ★** | 9.9 s |

\* These two rows have no winner, because they weren't measured alike. NoirEngine was made faster with this very sprite test, from 79,000 to 313,125, while the others ran it once or a few times as they are. And each engine's physics ran with its default settings: Bevy's step takes longer, and its stacks sink less than half as far. Box2D 3.2, tested alone, is faster than NoirEngine's physics and just as firm.

Of the rest, NoirEngine starts quickest, needs the least memory and makes the smallest export. An export has grown since, to 23 MB on Linux in v0.0.265, or 19 MB when it's made with a `noir` from a release. A game in Rust is slow to build from scratch, because it compiles the engine too. A game in [Noira](docs/noira.md) needs no build, and changes while it runs. [The full comparison](docs/engine-comparison.md) has twelve charts, the physics stability results and how everything was measured.


### Features

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| 2D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| 3D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |
| Switch levels while playing | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Web games | ✅ | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Official MCP server | ✅ | ❌ | ❌ | ❌ | 🟡 | 🟡 | ✅ | ❌ | 🟡 |
| Checked replays | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |

✅ built in, 🟡 partly, 🧩 community add-on, ❌ no. [All the feature tables](docs/feature-comparison.md) cover 2D, 3D, platforms and tools.

## How it works

```mermaid
flowchart LR
    A[AI agent] -->|MCP or JSON over TCP| B[noir CLI]
    A -->|writes| C[Scene files<br/>and Noira or Rust rules]
    B --> D[Engine crates<br/>ECS, physics, audio, render]
    C --> D
    D --> E[Desktop]
    D --> F[Web]
    D --> G[Android]
    B -->|replays, state hashes,<br/>screenshots, exam| A
```

A game is a folder: a text `main.scene` plus, if it needs rules of its own, a `main.na` in [Noira](docs/noira.md) or a small Rust crate. Every run is deterministic, so the same seed and inputs give the same state hash on every machine. The agent checks its work with headless runs, replays and screenshots instead of looking at a window.

## Quick start

Download `noir` from the [latest release](https://github.com/Noiraverse/NoirEngine/releases/latest). It is one file, and you don't need Rust.

Windows and Linux on x64 are supported for now: get `noir.exe` or `noir-linux`. Macs, ARM and Android are paused. Their code is still in the repository, but NoirEngine may not work there.

On Linux you need glibc 2.35 or later, which Ubuntu 22.04 has, and the libraries `libasound2` and `libudev1`, which most desktops have. Rename the file to `noir` and mark it as a program with `chmod +x noir`. GitHub tests Linux without a window, and nobody has heard sound there yet.

Then make a game with its rules in [Noira](docs/noira.md) and play it. In a terminal in the folder with the file, write `.\noir.exe` instead of `noir`, or `./noir` on Linux:

```sh
noir new mygame --noira      # a folder with main.scene and main.na
noir run --scene mygame      # play it in a window; it changes when you save a file
noir export mygame           # mygame/dist, ready to zip
noir export mygame --web     # mygame/dist-web, for any web host
noir projects                # a window with all your games
```

The first time, `noir` downloads Noira's compiler, about 2 MB. After that you can play without internet.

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

### Build it from source

You need this for games with Rust code of their own and to change the engine. Install Git and a recent stable [Rust toolchain](https://rustup.rs). On Windows, Rust also needs the Visual Studio C++ build tools, which its installer offers to set up. On Linux, install a C compiler and the sound and gamepad libraries first, or the build fails; the first line below does it on Debian or Ubuntu. On a machine without sound or gamepads, such as a server, only `build-essential` is needed if you add `--no-default-features` to `cargo install`.

```sh
sudo apt install build-essential pkg-config libasound2-dev libudev-dev   # Debian or Ubuntu only
git clone https://github.com/Noiraverse/NoirEngine
cd NoirEngine
cargo install --locked --path crates/noir_cli   # keep this folder: games build against it

noir run             # the built-in sample in a window
noir new mygame      # a new game with its code in Rust
cargo run --release --manifest-path mygame/Cargo.toml -- run   # play it with its code
noir export mygame   # mygame/dist, ready to zip
```

## Documentation

- [Guide](docs/guide.md): running games, scenes, screenshots, replays, the control channel, MCP, web and Android builds, and the repo layout
- [API for agents](docs/api.md), with [2D](docs/api-2d.md), [3D](docs/api-3d.md) and [input](docs/api-input.md)
- [Games in Noira](docs/noira.md): rules without Rust code, reloaded as you save
- [The exam](docs/exam.md): every check and its pass bar
- [Engine comparison](docs/engine-comparison.md) and [what a game costs an agent](docs/agent-cost.md)
- [Known issues](docs/known-issues.md), the [roadmap](docs/roadmap.md) and the [changelog](CHANGELOG.md)

## Sponsor

If NoirEngine is useful to you, you can [sponsor its development on GitHub](https://github.com/sponsors/kynthesis).

## License

Apache License, Version 2.0. Unless you explicitly state otherwise, any contribution you submit is licensed under the same terms, without any additional terms. Third-party crates and their licenses are listed in `THIRD-PARTY-NOTICES.md`.
