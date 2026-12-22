# Rattle experiments

**Status: working.** Everything here compiles, the proofs pass, and the Rattle results match the engine's Rust on every value (checked 2026-12-22 against Rattle commit 3237c149).

This folder holds parts of NoirEngine written in [Rattle](https://github.com/anthropics/rattle), a Rust dialect with proved contracts, next to the Rust versions they copy. The goal is a fair comparison of the two languages on the same game logic: does the Rattle version give the same results, how fast is it, how much code does it take, and how hard is it for an AI to write and prove.

Cargo never reads this folder. `cargo build` and `cargo test` work the same with or without it.

## What's here

| Rattle | Rust original | Proved |
|---|---|---|
| `noir_pcg32_new`, `noir_pcg32_next` in `rules/src/lib.rt` | `noir_core::Rng` | Yes: the state takes one LCG step, `inc` stays the same, a new generator's `inc` is odd, and nothing panics |
| `noir_pcg32_fill` in `rules/src/lib.rt` | a loop over `Rng::next_u32` | Yes: the loop ends and every index is in bounds |
| `noir_bounce_axis` in `rules/src/floats.rt` | the wall bounce in `noir_core::sample` | No: the default tactic doesn't handle floats yet, so the crate leaves this module out of its theorem |

`host/main.rs` is the Rust side. It calls the Rattle exports over the C ABI and checks them against the engine's own code: 1,000 seeds of 1,000 random draws each, and 100 runs of the sample's eight boxes for 600 frames. Every value has to match bit for bit. It then times both versions.

## Results

Median of three runs on the 16-thread dev PC, Rust at `-c opt` and Rattle at O3 with whole-program optimization:

| Test | Rust | Rattle |
|---|---|---|
| 50 million RNG draws, one call each | 100 ms | 790 ms |
| 50 million RNG draws, one `fill` call | 71 ms | 82 ms |
| 8 boxes for 20,000 frames, one bounce call per axis | 0.35 ms | 4.5 ms |

The Rattle code itself runs about 15% slower than Rust. The large gaps in the per-call rows come from the boundary: each call from Rust into Rattle costs about 14 ns, and Rust can inline its own version. Rattle code should own whole loops and be called rarely.

Size, without comments or blank lines: the generator and its seeding are about 27 lines of Rust and 30 of Rattle, and 4 of those Rattle lines are contracts. The 8-line `fill` loop needed a 9-line invariant file. The bounce is the same 10 lines in both.

Writing it took four compile rounds. Rattle caught one real difference on the first: `as u32` on a 64-bit value silently drops the high bits in Rust, and Rattle asks for that to be written out as a mask. The other fixes were a measure that used `.old` where it shouldn't and CRLF line endings, which AnTT rejects (`.gitattributes` here now forces LF). Breaking the generator on purpose, by adding 1 where it should add `inc`, made the build fail with the exact clause that no longer held.

## Running it

Rattle runs only on x86-64 Linux, so this goes in the `noir-build` WSL instance. You need the Rattle compiler, built from the checkout at `/home/noir/ref/rattle` (the path is set in `MODULE.bazel`). It is built there now. A fresh bootstrap took 5 hours on this PC, with WSL's memory raised to 28 GB in `.wslconfig`. This Ubuntu ships uutils coreutils, so the build ran with the GNU tools first on `PATH`.

```sh
cd /mnt/c/Users/Levi/Dev/NoirEngine/rattle
bazel build //rules         # proves the rules
bazel run -c opt //host:compare
```

## Limits

- A Rust program that calls into Rattle gets no whole-program verdict. Each Rattle function is proved against its contract, but nothing checks that the Rust caller keeps its side.
- Windows and macOS builds can't include Rattle code, so every Rattle module keeps a Rust twin, and the engine ships the Rust one.
- Background and sources are in `C:\Users\Levi\Dev\Reference\notes\rattle-interop.md`.
