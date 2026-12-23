# Games in Noira and other languages

One small game and four single rules, written in Noira and other languages. They only work out what happens, without an engine. [Noira against Rust](../noira/README.md) does that inside NoirEngine. A frame of a game at 60 frames a second has 16.7 ms for everything.

`game` is the one that counts most, because it has everything at once: 10,000 enemies hunt the player and slow down in a crowd, the player fires 100 shots a frame, and an enemy dies after three hits, scores a point, bursts into eight sparks and comes back somewhere else. About 8,700 shots and 1,500 sparks are in the air. It's written in Noira, Rust, C++, C, Zig and Odin. The [Noira version](../../crates/noir_rules/tests/noirengine/benchmarks/rules/game/main.na) is 86 lines.

The four rules are in thirteen other languages:

- `chase`: 10,000 enemies walk toward the player.
- `follow`: 10,000 enemies each walk toward another enemy.
- `hits`: 1,000 moving shots look for enemies within 8 pixels, out of 10,000.
- `spray`: a gun fires 100 shots a frame, and each disappears after one or two seconds. About 9,500 are alive at once.

Lower is better in all of these. They were measured in Noira's repository, where these benchmarks were before, with Noira 0.1.24 on Windows 11 and a Core i7-14700K with microcode 0x137, BIOS 1.C0 and four 16 GB modules of DDR5 at 6000 MT/s. **★** marks the best in each row:

| ms per frame, ↓ lower is better | Noira | C | C++ (AVX2) | Rust | Zig | Odin | C# | TypeScript | GDScript |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Whole game, tuned by hand | 0.129 | 0.134 | **0.078 ★** | 0.135 | 0.136 | 0.144 |  |  |  |
| Whole game, plain code | **0.129 ★** | 0.583 | 0.571 | 0.657 | 0.584 | 0.605 |  |  |  |
| 10,000 enemies walk to the player, tuned by hand | 0.0059 | **0.0057 ★** | 0.006 | 0.0058 | 0.0058 | 0.006 | 0.026 | 0.039 | 0.906 |
| 10,000 enemies walk to the player, plain code | **0.0059 ★** | 0.017 | 0.01 | 0.017 | 0.016 | 0.016 | 0.041 | 0.041 | 3.5 |
| 10,000 enemies walk to each other, tuned by hand | 0.0078 | 0.0071 | 0.0074 | 0.0071 | **0.0068 ★** | 0.0074 | 0.039 | 0.039 | 1.08 |
| 10,000 enemies walk to each other, plain code | **0.0078 ★** | 0.015 | 0.015 | 0.015 | 0.015 | 0.015 | 0.041 | 0.041 | 4.72 |
| 1,000 shots look for enemies, tuned by hand | 0.043 | 0.042 | 0.042 | 0.053 | 0.042 | **0.041 ★** | 0.067 | 0.068 | 1.35 |
| 1,000 shots look for enemies, plain code | **0.043 ★** | 3.27 | 5.61 | 3.2 | 3.48 | 3.26 | 7.18 | 8.25 | 736 |
| 100 new shots a frame, tuned by hand | 0.0067 | 0.0054 | 0.0063 | 0.0071 | **0.0046 ★** | 0.0069 | 0.019 | 0.02 | 0.56 |
| 100 new shots a frame, plain code | **0.0067 ★** | 0.01 | 0.036 | 0.035 | 0.0073 | 0.011 | 0.065 | 0.058 | 2.49 |

"Plain code" is what most people would write first, and "tuned by hand" is what an expert would write for speed. Noira has only one version, because its compiler does the tuning, so it has the same number in both rows. C++ (AVX2) is built for only this processor. An empty cell means that nobody has written the game in that language yet.

In plain code, Noira has the fastest game: 0.13 ms, where C++ needs 0.57 and Rust 0.66. It's also first in all four rules. The closest is Zig with new shots, which needs 9% more time. The compiler lays out the data, builds a grid and works on eight entities at a time without being asked.

Tuned by hand, C++ with AVX2 is still ahead in the whole game. It needs 0.08 ms, so it's 1.6 times as fast as Noira. The tuned versions without AVX2 need 0.13 to 0.15 ms, slightly more than Noira, which does use AVX2.

In each rule, at least one tuned version is still faster than Noira:

- Enemies walk to the player: C by 3%, and Zig and Rust by 2%, which is nearly a tie.
- Enemies walk to each other: Zig by 15%.
- Shots look for enemies: Odin by 4%, and C, C++ and Nim by 3%.
- New shots: Zig by 46%, C and D by 24%.

The game keeps the enemies' health as a plain number. As a `whole` field, which counts exactly and stops at its limits, it makes the game 14% slower in Noira 0.1.24: 0.147 ms. Since 0.1.31 the game is as fast with either. The other counters in the game cost nothing extra as `whole` fields. In `hits`, the damage that a shot takes from the health is a field too. If only the health is `whole`, the damage has to be converted. That made `hits` 31% slower in 0.1.36, with 0.056 ms where it takes 0.043. Since 0.1.37 it takes 0.044, and 0.043 with both as `whole` fields. In libraries built for engines, this conversion is still slow.

## Charts

Noira is orange, and the best result is on top with a gold band. An axis is logarithmic, and says so, when the slowest takes more than ten times as long as the fastest.

### Whole game

![Whole game, plain code: Noira is first with 0.129 ms](charts/game_plain.svg)

![Whole game, tuned by hand: C++ with AVX2 is first with 0.078 ms, and Noira second with 0.129](charts/game_tuned.svg)

Noira took 1.46 ms here in version 0.0.12, 0.54 in 0.0.15 and 0.22 in 0.0.24, when Rust still wrote its machine code. With its own compiler it took 0.20 in 0.1.3. It takes 0.13 in 0.1.15, mostly because it now keeps the enemies sorted from frame to frame too, and is just as fast in 0.1.24. C++ with AVX2 has gone from 0.09 to 0.08 since 0.0.24, because it now [keeps the enemies sorted](cpp/kept.h). The other tuned versions haven't changed since 0.0.15.

### Plain code

![10,000 enemies walk to the player, plain code](charts/chase_plain.svg)

![10,000 enemies walk to each other, plain code](charts/follow_plain.svg)

![1,000 shots look for enemies, plain code](charts/hits_plain.svg)

![100 new shots a frame, plain code](charts/spray_plain.svg)

Noira's lead in the third one comes from its grid. The others compare every shot with every enemy.

### Tuned by hand

![10,000 enemies walk to the player, tuned by hand](charts/chase_tuned.svg)

![10,000 enemies walk to each other, tuned by hand](charts/follow_tuned.svg)

![1,000 shots look for enemies, tuned by hand](charts/hits_tuned.svg)

![100 new shots a frame, tuned by hand](charts/spray_tuned.svg)

[The results for 0.1.24](results/i7-14700k-noira-0.1.24.md) have every number. There are also some for [0.1.15](results/i7-14700k-noira-0.1.15.md), for [0.1.3](results/i7-14700k-noira-0.1.3.md), for [0.0.24](results/i7-14700k-noira-0.0.24.md), for [0.0.15](results/i7-14700k-noira-0.0.15.md), for [0.0.14](results/i7-14700k-noira-0.0.14.md), with the same compiler and slower tuned versions, and for [0.0.12](results/i7-14700k-noira-0.0.12.md), [0.0.11](results/i7-14700k-noira-0.0.11.md) and [0.0.10](results/i7-14700k-noira-0.0.10.md). `hits` took 0.088 ms in 0.0.12, 0.097 in 0.0.15, 0.071 in 0.0.24, 0.07 in 0.1.3 and 0.043 in 0.1.15 and 0.1.24.

## Run them yourself

```
python bench/languages/run.py
```

You need Python 3. Noira is tested on Windows only, with the version that `noir` uses. Run a game in Noira once and `noir` downloads it. To test another one, put its path in `NOIRA_COMPILER`. Every other language is tested when its compiler is on the `PATH`, and named at the end when it isn't: `rustc`, `clang` (for C++, C and Nim), `zig`, `odin`, `ldc2` (for D), `nim`, `go`, `dotnet`, `node`, `bun`, `luajit` and `luau`. Microsoft's C++ compiler and Steam's Godot are found where they install themselves. For another Godot, set `GODOT` to its path. Go only works on Windows here, because its own clock is too coarse and the benchmark asks Windows instead.

Five rounds take about six minutes, most of it for GDScript and Lua. `--rounds 1` is quicker, and `--only noira,rust` tests just those. A full run saves its tables in [results/](results), named after the processor and the version of Noira, so you can compare versions. `python bench/languages/charts.py bench/languages/results/NAME.json` draws the charts from one of them and prints the first table. It exits with 1 if a language doesn't build or gives a different answer.

On processors with fast and slow cores, Windows moves programs between them and the times can double. So the script keeps every program on the fast cores. Close other programs first anyway.

## What every version does

Each version runs a rule as a whole frame: the rule first, then every moving thing moves by its speed. It plays 600 frames (120 for `hits`) and reports the median of the second half. The tables show the median of all rounds, but a program that needs more than 20 seconds runs only once.

The plain version is what most people would write first: a list of structs or objects and a simple loop. In `hits` it compares every shot with every enemy. In `game` it uses a simple grid, because no one would ship that many comparisons.

The tuned version is what an expert would write for speed. Each field has its own list, `hits` and `game` use a grid sorted by place, and languages with SIMD work on four numbers at a time (C# uses as many as the processor allows). A removed shot is replaced by the last one. Each compiler gets its fastest release settings; they are in [run.py](run.py). All programs are built for any 64-bit PC, so none uses newer instructions such as AVX, except where C#, JavaScript and LuaJIT compile for the processor they run on. A Noira program has both kinds of code and picks AVX2 when the processor has it. One extra row shows C++ built for only the processor it runs on.

The Noira games are built by a copy of `noirengine`, the framework for games, whose games time their frames ([bench.na](noira/bench.na)), so each frame is timed inside the program, like in every other language.

The tuned `game` goes furthest, because it's the one Noira has to beat:

- The enemies are sorted again in every frame, so that those close together on the map are close together in memory.
- The map is divided into squares a little wider than 16 pixels. Everyone within 16 is then always in 3 by 3 squares, and everyone within 8 in 2 by 2. The squares to search are worked out for four enemies or shots at once.
- A search always tests the first four enemies in every line of squares, and masks out those that don't belong. Asking first whether there are any is slower, because the processor often guesses the answer wrong.
- Counting the neighbors and steering happen in the same loop.
- A shot that hits gets one frame to live, so the loop that ages the shots removes it. Whether anything is dead or touches the player is also tested for four at once.
- C and C++ do all this for eight at a time when they are built for AVX2. The row for this processor only shows it for C++.
- With AVX2, C++ keeps the enemies sorted from frame to frame and moves only the few hundred that change square, arrive or die ([kept.h](cpp/kept.h)). The results up to 0.0.24 are from before that.

We made it in rounds. The first version was C, and measuring each part of a frame showed what to change next. Some ideas came from drafts of what Noira's compiler could write, such as the shared loop and working out four squares at once. Then C++, Rust, Zig and Odin got the same steps. Later a draft of sorted storage for Noira was faster than C++, so C++ with AVX2 got the same idea. The others stay as they are.

At the end, each program adds up a hash of every entity's exact numbers. Noira, Rust, C++, C, Zig, Odin, D, Nim, Go and C# must give the same hash. TypeScript, Lua, Luau and GDScript count with 64-bit numbers and round differently, so for them the sum of all numbers has to agree to one part in a million.

## Limits

- Nothing here draws, plays sound or uses a physics engine, and those take most of the time in many games.
- Swift is missing, because it needs a large install on Windows. [Jai](https://en.wikipedia.org/wiki/Jai_(programming_language)) is missing because its compiler is a closed beta, and [Mojo](https://mojolang.org/docs/faq/) because it only runs on Windows inside Linux (WSL).
- Godot runs from its editor program, whose scripts can be slower than in an exported game.
- We wrote all versions and know some of these languages better than others. If you can make one faster and it still gives the same answer, please send it.
