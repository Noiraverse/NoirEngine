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

Milliseconds a frame for the rules alone. Lower is better.

| Game | Computer | Noira | Rust | Rust, tuned |
|---|---|---|---|---|
| chase | Windows PC | 0.007 | 0.05 | 0.005 |
| horde | Windows PC | 0.20 | 0.32 | 0.14 |
| chase | Linux cloud machine | 0.013 | 0.096 | 0.010 |
| horde | Linux cloud machine | 0.308 | 0.653 | 0.291 |

Noira is about 7 times faster than ordinary Rust in chase, and about 2 times faster in horde (1.6 with Noira 0.0.18). Tuned Rust is the fastest in both.

The Linux numbers are with Noira 0.0.21, the median of 5 rounds of 600 frames on a shared machine whose speed changes over the day. The PC's are with Noira 0.0.18, whose search for nearby things was slower. That search takes most of the time in horde, where 0.0.18 took 0.426 on the Linux machine.

The first version of this page said that Noira was 5 to 20 times faster than ordinary Rust and level with tuned Rust. The Rust versions could be written better, and these are the better ones.

## What is compared

- **Noira** is `main.na`, exported with `noir export`. These numbers are from when an export turned the rules into Rust. Since NoirEngine v0.0.199, Noira's own compiler builds them for both `noir export` and `noir run`, and this page hasn't been measured again.
- **Rust** (`rust/src/plain.rs`) uses the fast loops that the engine's docs name, `join` and `join_mut`, and keeps enemies in a plain grid of lists. It has no `unsafe` code.
- **Rust, tuned** (`rust/src/tuned.rs`) borrows whole component arrays, works on many entities at a time with AVX2, and keeps its grid in flat lists. It is more than twice as long as the ordinary version and has some `unsafe` code. On a processor without AVX2 it does the same work with ordinary code, and ends in the same state.

Noira borrows whole arrays and uses AVX2 as the tuned version does, by itself. That is where its lead over ordinary Rust comes from, not from Rust being slow. All of them use the same engine, so moving, drawing and everything else takes the same time.

With `--window`, every drawn frame plays one step. `step` is the whole step with the rules in it, `prepare` lists what to draw, `draw` hands it to the graphics card's driver, `submit` waits for the card if it's behind, and `frame` is the median time from one shown frame to the next.
