# NoirEngine vs other engines

**These numbers are from the engine in Rust, which ended with v0.0.355.** The one in Noira hasn't been measured next to other engines yet. [bench/engine](../bench/engine/README.md) compares it with the last one in Rust.

Six engines ran the same small tests on one Windows PC: NoirEngine, Godot, Bevy, Fyrox, Unity and Unreal. It was on 21 and 22 December 2026, with NoirEngine 0.0.99, and 0.0.107 for the sprites. NoirEngine hasn't been measured there again since. The raw numbers, engine versions and machine specs are in [bench/results.json](bench/results.json). `python tools/bench_charts.py` redraws every chart from that file.

## Summary

The **Better** column says which way wins: ↑ higher numbers or ↓ lower ones. **★** marks the best in each row where the engines were measured alike. The sprites and the physics steps have no ★. [Why](#what-isnt-fair-here).

\* The sprite figure is from v0.0.107.

| | Better | NoirEngine v0.0.99* | Godot 4.8 | Bevy 0.20 | Fyrox 1.0 | Unity 6.7 | Unreal 5.9 |
|---|---|---|---|---|---|---|---|
| Sprites held at 60 fps | ↑ Higher | 313,125 | 36,500 | 81,000 | 3,312 | 32,000 | 73,000 |
| Physics step, 210-box pyramid | ↓ Lower | 0.13 ms | 0.54 ms | 0.56 ms | not run | 0.48 ms | not timed alone |
| Physics step, 500-ball pit | ↓ Lower | 0.35 ms | 2.7 ms | 2.3 ms | not run | 1.42 ms | not timed alone |
| Stacks stay standing | Yes | yes | no | yes | not run | pyramid yes, 10-box stack no | yes |
| Same physics result twice | Yes | yes, also across OSes | yes | yes | not run | yes | no |
| Game start to first frame | ↓ Lower | **0.55 s ★** | 1.5 s | 1.2 s | 0.7 s | 1.7 s | 3.6 s |
| Memory in the sprite test | ↓ Lower | **148 MB ★** | 469 MB | 779 MB | 260 MB | 1,025 MB | 1,172 MB |
| Windows export size | ↓ Lower | **17.1 MB ★** | 99.7 MB | 84 MB | 43.9 MB | 91.6 MB | 444 MB |
| Web export size | ↓ Lower | 11.7 MB | not measured | not measured | not measured | **5.7 MB ★** | experimental (source build only) |
| Export time | ↓ Lower | **0.57 s ★** | 5.5 s | 11.8 s | 6.9 s | 49 s | 232 s |
| Cold build, game in Rust | ↓ Lower | 116 s | no build step | 489 s | 250 s | **6.9 s ★** | 96 s |
| Rebuild after a one-line change, game in Rust | ↓ Lower | 2.8 s | no build step | 11.6 s | 6.9 s | **1.6 s ★** | 9.9 s |
| Install size | ↓ Lower | 1.95 GB | **1.5 GB ★** | 2.28 GB | 2.14 GB | 14.4 GB | 31.4 GB |
| Editor opens the project | ↓ Lower | no editor | **5.9 s ★** | no editor | not installed | 9.8 s | 17.0 s |

NoirEngine wins on memory, start time and export size. It loses on build times, because a game in Rust compiles the whole engine from source, while Unity and Unreal compile only the project's code against a prebuilt engine. A game in Noira needs no build. Unity's web build is half the size of NoirEngine's.

## What isn't fair here

- **Sprites.** NoirEngine was made faster with this very test. It held about 79,000 sprites before that, level with Bevy's 81,000, and 313,125 after. Nobody tuned the other engines for it, and four of them ran it once. Each also has a faster way than the one its users usually take, such as Entities in Unity, and those weren't tried. The test also looks at the 95th percentile of the frame times, so it says nothing about single slow frames.
- **Physics.** Every engine ran with its default settings. A physics engine that takes fewer or looser steps is faster and lets stacks sink further, and Bevy's stacks sank less than half as far as NoirEngine's. Since v0.0.284 the difference is smaller. Compare the speed and [how firm the stacks are](#physics-checks) together.
- **Age.** NoirEngine's numbers are from v0.0.99 and v0.0.107. An export has grown since then: on Linux a small game has 23 MB in v0.0.265, or 19 MB when it's made with a `noir` from a release. On Windows the `noir` of a release has 20.3 MB, and an export is about as large.

## Charts

Each chart sorts the best result to the top. NoirEngine is orange. An axis is logarithmic, and says so, when the values span more than ten times.

![Sprites held at 60 fps](bench/charts/sprites.svg)

NoirEngine holds 313,125 sprites, about 3.9 times Bevy's 81,000. Both figures are the median of five searches: NoirEngine's ranged from 305,625 to 330,000 and Bevy's from 70,875 to 83,000, so the ranges don't overlap. Unreal, Godot, Unity and Fyrox were searched once each. Neither NoirEngine nor Bevy hit a fixed limit: NoirEngine's instance buffer grows as needed, both present without vsync, and both ran out of frame time. NoirEngine went from about 79,000 to over 300,000 in v0.0.107, when its sample systems moved to the packed-array `join_mut` path and the renderer stopped allocating its instance list every frame.

![Physics step, 210-box pyramid](bench/charts/physics_pyramid.svg)

NoirEngine's step takes about a quarter of the time of the other engines in this test. Their defaults differ, and [Box2D 3.2](#speed-and-accuracy-together) is faster.

![Physics step, 500-ball pit](bench/charts/physics_ball_pit.svg)

Unity's Box2D comes second here.

![Game start to first frame](bench/charts/first_frame.svg)

NoirEngine starts fastest. Unreal's first-ever run took 48 s while it built its shader cache; later runs took 3.6 s.

![Memory during the sprite test](bench/charts/ram.svg)

NoirEngine uses about a seventh of the memory Unity or Unreal use.

![Windows export size](bench/charts/export_size.svg)

NoirEngine shipped smallest, with 17.1 MB at v0.0.99. Unreal's figure leaves out a 236 MB debug-symbols file that the package also contains.

![Web export size](bench/charts/web_size.svg)

Unity wins here: its web build is half the size of NoirEngine's.

![Export time](bench/charts/export_time.svg)

`noir export` copies an already-built game, so it takes half a second. Unreal cooks content and compiles a Shipping build.

![Cold build](bench/charts/cold_build.svg)

NoirEngine loses to Unity and Unreal here: it compiles the engine itself, which they ship prebuilt.

![Rebuild after a one-line change](bench/charts/incremental_build.svg)

Unity's script compile beats NoirEngine's 2.8 s Rust rebuild.

![Install size](bench/charts/install_size.svg)

The three Rust engines share the same Rust toolchain, 1.40 GB. What differs is the crate sources each one downloads: 550 MB for NoirEngine (338 crates), 740 MB for Fyrox (592) and 874 MB for Bevy (573). Godot is smallest.

![Editor opens the project](bench/charts/editor_open.svg)

NoirEngine and Bevy have no editor. Unreal's first open took 66 s while it compiled shaders.

## Physics checks

The same three scenes ran in every engine with physics: 10 boxes stacked, a 20-row pyramid of 210 boxes, and 500 balls dropped into a pit. Each ran for 10 seconds at 60 steps a second with default settings.

| | NoirEngine | Godot | Bevy (Avian) | Unity (Box2D) | Unreal (Chaos) |
|---|---|---|---|---|---|
| 10-box stack | held (drift 0.00, sank 1.93) | fell (drift 51, sank 81) | held (drift 0.01, sank 0.76) | fell (drift 84, sank 90) | held (drift 0.18, sank 0.01) |
| 210-box pyramid | held (drift 0.62, sank 1.84) | collapsed, 81 boxes off the base | held (drift 0.21, sank 0.71) | held (drift 1.44) | held (drift 0.78) |
| 500-ball pit | all inside, at rest | 5 balls bounced out | all inside, at rest | all inside | all inside |
| Same hash twice | yes, and the same on Windows, Linux and WebAssembly | yes | yes | yes | no |

Bevy's Avian holds stacks firmer than NoirEngine (sinking 0.76 against 1.93). Since v0.0.284 NoirEngine's stack sinks 1.09 and its pyramid 1.08, measured on Linux. Unreal's physics follows the real frame time by default, so two runs end in different places.

## Speed and accuracy together

These ran later, on 23 December 2026, on a Linux computer in the cloud with one processor core. The times can't be compared with the ones above.

| | NoirEngine | Box2D 3.2 | Godot 4.8 | Box2D 2.4 |
|---|---|---|---|---|
| Step, 210-box pyramid | 0.14 ms (Rapier alone, with NoirEngine's settings) | **0.07 to 0.09 ms** | not timed | not timed |
| The pyramid sinks by | **1.08** since v0.0.284, 1.84 before | 1.81 | not measured | not measured |
| A block 100 times as heavy sinks into the box below by | **1.5** since v0.0.284, 2.6 before | not measured | about 20 | about 20 |
| A pendulum's height after a minute | **100%** since v0.0.252 | 99% | 68% | not measured |

Box2D 3.2 is the fastest physics here. It was as firm as NoirEngine's until v0.0.284 made stacks firmer, which takes up to a third longer for the pyramid. NoirEngine is better with heavy things on light ones. A falling body is within 0.4% of the exact place, where the others are up to 1.7% off.

## How each number was measured

- **Machine.** Windows 11 Pro, AMD Ryzen 7 5700X3D, 32 GB RAM, NVIDIA GeForce RTX 4070 Ti SUPER (driver 621.24). Nothing else heavy ran during a test.
- **Runs.** Median of three unless noted. Godot, Bevy and Fyrox were measured on 2026-12-21 and 22; NoirEngine, Unity and Unreal on 2026-12-22.
- **Sprites.** 8x8 sprites bounce in a 320x180 world drawn in a 640x360 window with vsync off, each engine in a real window. For a given count the test skips 60 warm-up frames, then records the gap between presented frames for 10 seconds; the count holds if the 95th-percentile gap is at most 16.7 ms. A binary search finds the largest count that holds, to within 1%. Each engine does it the way its users usually would: GDScript and MultiMesh in Godot, one `Sprite` entity per box in Bevy, a scene node per box in Fyrox, a GameObject with a SpriteRenderer per box in Unity, one instanced static mesh in Unreal, and the built-in sample (one entity per box, drawn by the sprite renderer) in NoirEngine, started with `NOIR_BENCH_BOXES=N NOIR_BENCH_STATS=1 noir run`. NoirEngine and Bevy, the top two, were searched five times; the others once. The 95th percentile can't see one slow frame in sixty, and NoirEngine had one: until v0.0.255 every 60th frame took a hash of the state, about 50 ms with 20,000 sprites. The other engines' slowest frames weren't recorded.
- **Physics.** Godot Physics 2D, Avian 0.8 in Bevy, Box2D in Unity (stepped by hand with `Physics2D.Simulate`, at 1 unit = 10 px), Chaos in Unreal (bodies locked to a plane). The ms figure is the physics step alone, except Godot's and Bevy's, which include a little engine overhead. Unreal's step couldn't be separated from rendering: a whole frame took 2.4 ms for the pyramid and 6.9 ms for the ball pit. Fyrox uses Rapier, as NoirEngine does, so its physics wasn't run.
- **First frame.** Wall time from starting the exported game to its exit right after the first frame.
- **Memory.** The largest working set, child processes included, sampled every 250 ms while the sprite test ran.
- **Export.** Size of the folder a player needs, without debug symbols. NoirEngine's is Breakout. Godot's export took 5.0 to 6.5 s. Unity's time is the whole batch-mode run, editor start included (the build alone took 38 s).
- **Builds.** A cold build starts from an empty build folder with dependencies already downloaded: `cargo build --release` for the Rust engines, the C++ editor target for Unreal, and the C# scripts for Unity. "One-line change" is an edit to one game source file.
- **Install size.** The editor, or for the Rust engines the Rust toolchain plus crate sources. The toolchain is the stable Windows one as rustup installs it by default, without extra targets (1,404 MB). Each Rust engine adds the unpacked sources and downloaded `.crate` files of every crate its test project's Cargo.lock names, measured on 2026-12-22: NoirEngine 485.0 + 64.7 MB, Bevy 0.20 770.7 + 103.3 MB, Fyrox 1.0 651.6 + 88.8 MB. NoirEngine's own repository adds 2.2 MB. Unity's includes Windows and Web build support; Godot's includes export templates.
- **Godot's own benchmarks.** [bench/godot](../bench/godot) plays 17 of them in both engines. Its numbers aren't here yet.
- The test projects for the other engines aren't in this repo yet, so these results can't be reproduced from it alone.

## Feature parity

The feature tables are in [feature-comparison.md](feature-comparison.md).
