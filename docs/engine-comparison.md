# NoirEngine vs other engines

The same exam items, run on the same machine. Godot's test projects live outside this repo in `Reference/godot-exam/`. Each one does what the matching `noir exam` item does.

Machine: Windows 11, NVIDIA GeForce RTX 4070 Ti SUPER (Vulkan).
Versions: NoirEngine v0.0.14 (release build), Godot 4.8-stable (commit 6b1d9928d). Measured 2026-12-21.

Godot ran from two copies of the same build: the official zip from GitHub (`4.8.stable.official`) and the Steam copy (`4.8.stable.steam`). Both gave the same results and the same physics hashes, with timings within a few percent of each other. The table shows the zip copy's timings.

## Results per item

| Item | NoirEngine | Godot 4.8 | Notes |
|---|---|---|---|
| speed.sprites: 8x8 boxes in a 320x180 world drawn at 640x360, most that hold 60 fps | 64,000 to 128,000 (128,000 sits right at 16.7 ms, so it varies between runs) | 32,000 (`draw_rect`) / 32,000 (MultiMesh) | Both double the count from 1,000 until the median frame takes over 16.7 ms. Godot took 27 ms a frame at 64,000. |
| core.determinism: same seed, same state hash | pass | no built-in state hash | Godot has no engine-level state hash to compare. |
| physics.box_stack: 10 boxes of 10x10 stand for 10 s | pass: drift 0.00, sank 1.93, 0.01 ms a step | fail: the stack fell (drift 51, sank 81), 0.03 ms a step | |
| physics.pyramid: 20 rows, 210 boxes of 6x6 | pass: drift 0.62, sank 1.84, 0.10 ms a step | fail: collapsed, 81 boxes ended outside the base, 0.54 ms a step | |
| physics.ball_pit: 500 balls of radius 2 fall into a pit 120 wide | pass: all 500 inside and at rest, 0.27 ms a step | fail: 5 balls bounced out, 2.7 ms a step | |
| physics.determinism: two runs, same hash | pass: same hash on Windows debug, Windows release and Linux | same hash twice on this machine; not checked across machines | Godot Physics 2D makes no cross-platform promise. |
| games.* | not built yet | not run yet | Coming with each exam game. |

Godot ran its built-in 2D physics (Godot Physics 2D; Jolt is 3D only) with default settings, gravity 600 and 60 ticks a second, headless with `--fixed-fps 60`. Its ms-per-step is wall time per frame, so it includes a little engine overhead beyond physics. Godot's stacks might hold with tuned solver settings, but these are the defaults a new project gets.

How the timing differs: NoirEngine times update plus draw plus waiting for the GPU, offscreen. Godot times the gap between frames in a 640x360 window with vsync off. In Godot the per-box update runs in GDScript, which is how a Godot user would usually write it. Part of the gap comes from GDScript itself, not only from the renderer.

## Feature parity

| Area | NoirEngine | Godot 4.8 |
|---|---|---|
| Scenes | Plain text, one line per component, stable ids, live reload | `.tscn` text scenes and a visual editor |
| 2D physics | Rapier, deterministic across machines; bodies, box and ball colliders, sensors, contact events | Built in (Godot Physics 2D) |
| Text and UI | Built-in 5x7 pixel font for scores and labels; no UI widgets yet | Full UI system and fonts |
| Audio | None yet | Built in, with buses |
| Tooling for agents | No prompts, JSON logs, result file, replays with state hashes, control channel, MCP server, `noir exam` | CLI, headless mode and editor plugins; no built-in replay, state hash or agent control channel |
| Editor | None by design | Full editor |
