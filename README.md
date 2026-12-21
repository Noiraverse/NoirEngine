# NoirEngine

An open-source, AI-first game engine for 2D and 3D. No editor: games are written entirely by AI.

**Status:** early development. The core is pre-release and its API will change.

## Quick start

Requires a recent stable Rust toolchain.

```sh
cargo run -p noir_cli -- run --seed 42
```

This opens a window and plays the built-in sample: colored boxes bouncing around at a fixed 60 Hz. Press R to reverse them, S to spawn one and D to despawn one. Esc quits. Add `--record run.txt` to save what you pressed as a replay.

Without a window:

```sh
cargo run -p noir_cli -- run --headless --frames 600 --seed 42 --dump
```

This runs 600 steps, prints the final world state as sorted text, and prints its hash. The same seed and frame count always give the same hash.

Every run is built for scripts and AI agents. `noir` never asks questions. It logs JSON lines to stderr (or to `--log FILE`) and writes `noir-result.json` (or `--result FILE`) with the status, exit code, reason, seed, frame count, final hash and a state hash every 60 frames. Exit codes are 0 for pass, 1 when a replay diverges, 2 for bad usage or a bad input file, and 3 when no window or GPU is available.

## Screenshots

Headless runs can save PNGs without opening a window, so an agent can look at what it built:

```sh
cargo run -p noir_cli -- run --headless --frames 600 --screenshot 0:start.png --screenshot 600:end.png
```

`FRAME:PATH` saves the state after that many frames, and frame 0 is the start. Each screenshot is 640x360 and is listed in the result file with a pixel hash. Pixel hashes repeat on the same machine, but different GPUs and drivers can produce slightly different pixels. Compare them only between runs on one machine. State hashes are the cross-machine check. Rendering only reads the world, so it never changes them.

With no hardware GPU, `noir` falls back to a software one: WARP on Windows, or Mesa's lavapipe on Linux (`sudo apt install mesa-vulkan-drivers`).

## Inputs and replays

Inputs are plain text, one line per action:

```text
noir-replay 1
seed 42
frames 600
input 100 reverse
input 250 spawn
```

The sample understands `reverse`, `spawn` and `despawn`. Run a script and record the result:

```sh
cargo run -p noir_cli -- run --headless --replay script.txt --record run.txt
```

`run.txt` gets the same inputs plus a `checkpoint FRAME HASH` line every 60 frames (change it with `--checkpoint-every N`). Replaying it checks each checkpoint and stops at the first one that doesn't match, naming that frame and the last one that did:

```sh
cargo run -p noir_cli -- run --headless --replay run.txt
```

## Layout

- `crates/noir_core`: deterministic ECS (entities, components, fixed-step schedule, seeded RNG, state dump and hash). Systems queue spawns and despawns with `World::defer`, and the schedule applies them after each system in the order they were queued. The `replay` module holds the input format and checkpoint runner.
- `crates/noir_render`: the 2D sprite renderer, built on wgpu with WGSL shaders. It batches sprites that share a texture, draws through an orthographic camera, and renders offscreen for screenshots. It reads world state and nothing in the simulation depends on it.
- `crates/noir_cli`: the `noir` command-line tool and the window player.

Third-party crates and their licenses are listed in `THIRD-PARTY-NOTICES.md`.

## License

Licensed under the Apache License, Version 2.0. Unless you explicitly state otherwise, any contribution you submit is licensed under the same terms, without any additional terms.
