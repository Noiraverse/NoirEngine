# Roadmap

The open bugs are on the [known issues](known-issues.md) page. Plans change, and each step is in the [changelog](../CHANGELOG.md) when it's done.

Since v0.0.356 the whole engine is written in [Noira](https://github.com/Noiraverse/Noira) and draws with [Noice](https://github.com/Noiraverse/Noice). It can't do everything yet that the engine in Rust could. Work on NoirEngine has paused since v0.0.373, on 26 December 2026, because Noira, Noice and Norizon come first. This is the order of work after that:

1. **Changes while a game runs.** Saving a file builds the whole game again and starts it from the beginning. Only its rules should be built, and the score and the level should stay.
2. **Drawing.** Pictures for bumps, metal and glow on models, skies from a picture, and models with three kinds of packing. A test should compare what a window shows.
3. **For AI agents.** Drive a running game, look into it and time its parts, as `--control`, `noir mcp` and `--profile` did.
4. **Two players over the network.**
5. **Linux, phones and the web.** Noice needs windows there first.

After that come better lighting, smoother edges and, for graphics cards that have it, upscaling and ray tracing. All of that will be optional.

## Still to measure

- The memory of `bench/engine/sprites`, `horde` and `chase` in a window with v0.0.372 or later, on both computers in [bench/engine](../bench/engine/README.md). Up to v0.0.371 it rose at the end of a game. The fix is only tested without a real graphics card.
- 20,000 squares and the slowest 1% of frames in 3D on the UHD 770, with v0.0.369 or later.
- One frame after a change in the rules, with v0.0.370 or later. On the i7-14700K, it took 124 ms with v0.0.367 and 122 ms with the engine in Rust. Building a game takes 15 to 20% less time since then.
- [NoirEngine against Godot](../bench/godot/README.md) with the engine in Noira.
