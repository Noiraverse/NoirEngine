# NoirEngine

An open-source, AI-first game engine for 2D and 3D. No editor: games are written entirely by AI.

**Status:** early development. The core is pre-release and its API will change.

## Quick start

Requires a recent stable Rust toolchain.

```sh
cargo run -p noir_cli -- run --headless --frames 600 --seed 42 --dump
```

This runs the built-in sample for 600 fixed 60 Hz steps with seed 42, prints the final world state as sorted text, and prints its hash. The same seed and frame count always give the same hash.

Every run is built for scripts and AI agents. `noir` never asks questions. It logs JSON lines to stderr (or to `--log FILE`) and writes `noir-result.json` (or `--result FILE`) with the status, exit code, reason, seed, frame count, final hash and a state hash every 60 frames. Exit codes are 0 for pass, 1 when a replay diverges, and 2 for bad usage or a bad input file.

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
- `crates/noir_cli`: the `noir` command-line tool.

## License

Licensed under the Apache License, Version 2.0. Unless you explicitly state otherwise, any contribution you submit is licensed under the same terms, without any additional terms.
