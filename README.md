<p align="center"><img src="assets/logo/noirengine_logo.png" alt="NoirEngine logo: a crescent moon with gear teeth and a cat sitting on it" width="544"></p>

# NoirEngine

An open-source, AI-first game engine for 2D and 3D games, written in [Noira](https://github.com/Noiraverse/Noira). It has no editor: an AI agent writes the game as plain text, a scene and its rules, runs it without a window, checks it with replays and state hashes, and exports it.

**Status:** early development. The API will change.

- `noir` is one file of about 7 MB, and needs nothing beside it.
- Games play in a window on Windows with x64. On Linux they play without a window, for tests. Macs, phones and the web are paused.
- 41 [examples](examples), 11 of them whole games.

Since v0.0.356 there is no Rust in NoirEngine. The [changelog](CHANGELOG.md) says what stopped with it for now, and [known issues](docs/known-issues.md) lists the main problems.

## Games

### Sample games

Their rules are in [Noira](docs/noira.md), in `examples/`, and each has a recording that `noir test` plays.

| | | | |
|---|---|---|---|
| ![Pong](docs/images/pong.png) Pong | ![Breakout](docs/images/breakout.png) Breakout | ![Flappy](docs/images/flappy.png) Flappy | ![Runner](docs/images/runner.png) Runner |
| ![Swarm](docs/images/invaders.png) Swarm | ![Crossing](docs/images/frogger.png) Crossing | ![Drift](docs/images/asteroids.png) Drift | ![Climb](docs/images/platformer.png) Climb |
| ![Block Hop](docs/images/platformer_3d.png) Block Hop (3D) | ![Loop](docs/images/kart.png) Loop (3D) | ![Ring](docs/images/arena.png) Ring (3D) | |

### Built by AI agents

Twelve AI agents each got this repo and a short description of a game. All twelve delivered one that works, with a recorded win that replays correctly. There are six games, each built twice. That was with an older version, for games in Rust.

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

## How it compares

Six engines ran the same tests on one PC in December 2026. That was NoirEngine v0.0.99, with its engine in Rust, so the numbers don't hold for the one in Noira. [The comparison](docs/engine-comparison.md) has them all.

[bench/engine](bench/engine/README.md) compares the last engine in Rust with the new one.

### Features

| | NoirEngine | Godot | Bevy | Fyrox | Unity | Unreal | GameMaker | Defold | Phaser |
|---|---|---|---|---|---|---|---|---|---|
| 2D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| 3D physics | ✅ | ✅ | 🧩 | ✅ | ✅ | ✅ | ❌ | ✅ | ❌ |
| Switch levels while playing | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ |
| Web games | ❌ | ✅ | ✅ | ✅ | ✅ | 🟡 | ✅ | ✅ | ✅ |
| Official MCP server | ❌ | ❌ | ❌ | ❌ | 🟡 | 🟡 | ✅ | ❌ | 🟡 |
| Checked replays | ✅ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ |

✅ built in, 🟡 partly, 🧩 community add-on, ❌ no. [All the feature tables](docs/feature-comparison.md) cover 2D, 3D, platforms and tools.

## How it works

```mermaid
flowchart LR
    A[AI agent] -->|writes| C[main.scene and main.na]
    C --> B[noir]
    B -->|with Noira's compiler| D[A program:<br/>the game, the engine and Noice]
    D --> E[A window on Windows]
    D -->|replays, state hashes,<br/>screenshots| A
```

A game is a folder: a text `main.scene` plus, if it needs rules of its own, a `main.na` in [Noira](docs/noira.md). Every run is deterministic, so the same seed and inputs give the same state hash on every machine. The agent checks its work with headless runs, replays and screenshots instead of looking at a window.

## Quick start

Download `noir.exe` from the [latest release](https://github.com/Noiraverse/NoirEngine/releases/latest), or `noir-linux` for Linux. In a terminal in the folder with the file, write `.\noir.exe` instead of `noir`. Then make a game and play it:

```sh
noir new mygame              # a folder with main.scene and main.na
noir run --scene mygame      # play it in a window; new rules count as soon as you save them
noir export mygame           # mygame/dist, ready to zip
noir projects                # a window with all your games
```

A release from before v0.0.356 is still the older engine.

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

[The guide](docs/guide.md#build-it-from-source) says how to build `noir` from its source, which takes a second.

## Documentation

- [Games in Noira](docs/noira.md): the language and a whole small game
- [Guide](docs/guide.md): running games, screenshots, replays, building NoirEngine, and what is where in the repository
- [API](docs/api.md), with [2D](docs/api-2d.md), [3D](docs/api-3d.md) and [input](docs/api-input.md)
- [How the engine is tested](docs/testing.md)
- [Known issues](docs/known-issues.md), the [roadmap](docs/roadmap.md) and the [changelog](CHANGELOG.md)

## Sponsor

If NoirEngine is useful to you, you can [sponsor its development on GitHub](https://github.com/sponsors/kynthesis).

## License

Apache License, Version 2.0. Unless you explicitly state otherwise, any contribution you submit is licensed under the same terms, without any additional terms. What NoirEngine contains from others is in `THIRD-PARTY-NOTICES.md`.
