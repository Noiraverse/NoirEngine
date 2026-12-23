# Noira against Rust

The same two games three times over: in Noira, in Rust as the engine's docs teach it, and in Rust tuned for speed. All three end in exactly the same state, which the script checks.

- **chase**: 10,000 enemies walk toward the player.
- **horde**: the same with 2,500 flying shots. A shot hurts every enemy within 8 units. Dead enemies and spent shots are replaced, and the score goes up.

```sh
cargo build --release
python tools/bench_noira.py             # the rules, without a window
python tools/bench_noira.py --window    # whole frames too, drawn in a window
```

## Results

Milliseconds a frame for the rules alone, without what happens once at the start. Lower is better.

| Game | Noira | Rust | Rust, tuned |
|---|---|---|---|
| chase | 0.017 | 0.049 | 0.005 |
| horde | 0.181 | 0.315 | 0.142 |

Noira is about 3 times faster than ordinary Rust in chase, and 1.7 times faster in horde. Tuned Rust is the fastest in both.

This was measured on 23 December 2026 on a Windows PC with a Core i7-14700K, with NoirEngine 0.0.199 and Noira 0.1.24. Each number is the median of 7 runs. In NoirEngine 0.0.195, which exported Noira through Rust, chase took 0.006 and horde 0.142.

`noir run` uses the same machine code. The rules of chase take 0.029 ms a frame there and those of horde 0.201, where they took 3.4 and 6.0 with 0.0.195.

The first version of this page said that Noira was 5 to 20 times faster than ordinary Rust and level with tuned Rust. The Rust versions could be written better, and these are the better ones.

## What is compared

- **Noira** is `main.na`, exported with `noir export`. Noira's own compiler builds it.
- **Rust** (`rust/src/plain.rs`) uses the fast loops that the engine's docs name, `join` and `join_mut`, and keeps enemies in a plain grid of lists. It has no `unsafe` code.
- **Rust, tuned** (`rust/src/tuned.rs`) borrows whole component arrays, works on many entities at a time with AVX2, and keeps its grid in flat lists. It is more than twice as long as the ordinary version and has some `unsafe` code. On a processor without AVX2 it does the same work with ordinary code, and ends in the same state.

Noira borrows whole arrays and uses AVX2 as the tuned version does, by itself. That is where its lead over ordinary Rust comes from, not from Rust being slow. All of them use the same engine, so moving, drawing and everything else takes the same time.

With `--window`, every drawn frame plays one step. `step` is the whole step with the rules in it, `prepare` lists what to draw, `draw` hands it to the graphics card's driver, `submit` waits for the card if it's behind, and `frame` is the median time from one shown frame to the next.
