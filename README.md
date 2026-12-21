# NoirEngine

An AI-first 2D and 3D game engine. No editor: games are built entirely by AI through code, text scenes and a command-line toolchain.

**Status:** early development. The core is pre-release and its API will change.

## Quick start

Requires a recent stable Rust toolchain.

```sh
cargo run -p noir_cli -- run --headless --frames 600 --seed 42 --dump
```

This runs the built-in sample for 600 fixed 60 Hz steps with seed 42, prints the final world state as sorted text, and prints its hash. The same seed and frame count always give the same hash.

## Layout

- `crates/noir_core`: deterministic ECS (entities, components, fixed-step schedule, seeded RNG, state dump and hash).
- `crates/noir_cli`: the `noir` command-line tool.

## License

Licensed under the Apache License, Version 2.0. Unless you explicitly state otherwise, any contribution you submit is licensed under the same terms, without any additional terms.
