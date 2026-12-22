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

Milliseconds a frame for the rules alone, the median of 7 rounds of 600 frames. Lower is better.

| Game | Noira | Rust | Rust, tuned |
|---|---|---|---|
| chase | 0.018 | 0.402 | 0.015 |
| horde | 0.487 | 2.603 | 0.575 |

These are from a shared Linux cloud machine whose speed changes from minute to minute, so read them as rough: rounds of the same game differ by up to a factor of two. The gap between Noira and ordinary Rust is far larger than that. The one between Noira and tuned Rust isn't, so call those two equal.

## What is compared

- **Noira** is `main.noira`, exported with `noir export`. `noir run` reads the rules line by line instead, which is far slower, and this doesn't measure it.
- **Rust** (`rust/src/plain.rs`) lists the entities and then reads and changes their components one by one. Its grid of enemies is a `HashMap`.
- **Rust, tuned** (`rust/src/tuned.rs`) borrows whole component arrays, works on 64 entities at a time with AVX2, and keeps its grid in flat lists. It is twice as long as the ordinary version, and it has one `unsafe` call.

Noira does what the tuned version does, by itself. That is where its lead over ordinary Rust comes from, not from Rust being slow. All of them use the same engine, so moving, drawing and everything else takes the same time.

With `--window`, every drawn frame plays one step. `step` is the whole step with the rules in it, `prepare` lists what to draw, `draw` hands it to the graphics card's driver, `submit` waits for the card if it's behind, and `frame` is the median time from one shown frame to the next.
