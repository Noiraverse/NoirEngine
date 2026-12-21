# Rattle experiments

**Status: untested.** No Rattle compiler has been built on this PC yet, so nothing in this folder has been compiled. Expect the first build to need fixes.

This folder holds parts of NoirEngine written in [Rattle](https://github.com/anthropics/rattle), a Rust dialect with proved contracts, next to the Rust versions they copy. The goal is a fair comparison of the two languages on the same game logic: does the Rattle version give the same results, how fast is it, how much code does it take, and how hard is it for an AI to write and prove.

Cargo never reads this folder. `cargo build` and `cargo test` work the same with or without it.

## What's here

| Rattle | Rust original | Proved |
|---|---|---|
| `noir_pcg32_new`, `noir_pcg32_next` in `rules/src/lib.rt` | `noir_core::Rng` | Yes: the state takes one LCG step, `inc` stays the same, a new generator's `inc` is odd, and nothing panics |
| `noir_bounce_axis` in `rules/src/floats.rt` | the wall bounce in `noir_core::sample` | No: the default tactic doesn't handle floats yet, so the crate leaves this module out of its theorem |

`host/main.rs` is the Rust side. It calls the Rattle exports over the C ABI and checks them against the engine's own code: 1,000 seeds of 1,000 random draws each, and 100 runs of the sample's eight boxes for 600 frames. Every value has to match bit for bit. It then times both versions.

The timings favour Rust. Its version can be inlined, while every Rattle call crosses an FFI boundary.

## Running it

Rattle runs only on x86-64 Linux, so this goes in the `noir-build` WSL instance. You need the Rattle compiler, built from the checkout at `/home/noir/ref/rattle` (the path is set in `MODULE.bazel`). The official bootstrap takes 4 to 6 hours and about 32 GB of RAM.

```sh
cd /mnt/c/Users/Levi/Dev/NoirEngine/rattle
bazel run //host:compare
```

## Limits

- A Rust program that calls into Rattle gets no whole-program verdict. Each Rattle function is proved against its contract, but nothing checks that the Rust caller keeps its side.
- Windows and macOS builds can't include Rattle code, so every Rattle module keeps a Rust twin, and the engine ships the Rust one.
- Background and sources are in `C:\Users\Levi\Dev\Reference\notes\rattle-interop.md`.
