# NoirEngine vs other engines

The same exam items, run on the same machine. Godot's test projects live outside this repo in `Reference/godot-exam/`. Each one does what the matching `noir exam` item does.

Machine: Windows 11, NVIDIA GeForce RTX 4070 Ti SUPER (Vulkan).
Versions: NoirEngine v0.0.14 (release build), Godot 4.8-stable (commit 6b1d9928d), Bevy 0.20.1 with Avian 0.8.0 for physics, Fyrox 1.0.1. Measured 2026-12-21. The test projects for the other engines live outside this repo in `Reference/godot-exam/` and `Reference/engine-exam/`.

Godot ran from two copies of the same build: the official zip from GitHub (`4.8.stable.official`) and the Steam copy (`4.8.stable.steam`). Both gave the same results and the same physics hashes, with timings within a few percent of each other. The table shows the zip copy's timings.

## Results per item

| Item | NoirEngine | Godot 4.8 | Bevy 0.20 | Fyrox 1.0 |
|---|---|---|---|---|
| speed.sprites: most 8x8 boxes in a 320x180 world, drawn at 640x360, that hold 60 fps | 64,000 to 128,000 (128,000 sits right at 16.7 ms, so it varies between runs) | 32,000 (`draw_rect` and MultiMesh alike; 27 ms at 64,000) | 64,000 (11.2 ms; 22.3 ms at 128,000) | 2,000 (11.7 ms; 44.7 ms at 4,000) |
| physics.box_stack: 10 boxes of 10x10 stand for 10 s | pass: drift 0.00, sank 1.93, 0.01 ms a step | fail: the stack fell (drift 51, sank 81), 0.03 ms a step | pass (Avian): drift 0.01, sank 0.76, 0.34 ms a step | not run |
| physics.pyramid: 20 rows, 210 boxes of 6x6 | pass: drift 0.62, sank 1.84, 0.10 ms a step | fail: collapsed, 81 boxes outside the base, 0.54 ms a step | pass (Avian): drift 0.21, sank 0.71, 0.56 ms a step | not run |
| physics.ball_pit: 500 balls of radius 2 fall into a pit 120 wide | pass: all inside and at rest, 0.27 ms a step | fail: 5 balls bounced out, 2.7 ms a step | pass (Avian): all inside and at rest, 2.3 ms a step | not run |
| physics.determinism: same hash on repeat runs | pass, and the same on Windows debug, Windows release and Linux | same hash twice on this machine | same hash twice on this machine | not run |
| core.determinism: engine-level state hash | yes | no | no | no |
| text.render | pass | not run | not run | not run |
| games.* | not built yet | not run | not run | not run |

Each engine ran the same scene, the way a user of that engine would usually write it:
- Godot: GDScript for the box updates, Godot Physics 2D with default settings (Jolt is 3D only). Godot's stacks might hold with tuned solver settings, but these are the defaults a new project gets.
- Bevy: an ECS system for the box updates and one `Sprite` entity per box. Physics used Avian with default settings. Avian's ms-per-step is the whole Bevy app update (scheduling included), not only the solver.
- Fyrox: one `Rectangle` scene node per box, moved from the plugin each frame. Its physics wasn't run. Fyrox's 2D physics is Rapier, the same library NoirEngine uses, so it would mostly measure the same solver.
- NoirEngine's ms-per-step is the physics system alone, timed around the schedule.

Avian holds stacks firmer than NoirEngine at the moment (0.76 sinking against 1.93). Tuning Rapier's contact settings is a NoirEngine to-do.

Godot's physics ran headless with `--fixed-fps 60`, gravity 600 and 60 ticks a second. Its ms-per-step is wall time per frame, so it includes a little engine overhead beyond physics.

How the sprite timing differs: NoirEngine times update plus draw plus waiting for the GPU, offscreen. Godot, Bevy and Fyrox time the gap between frames in a 640x360 window with vsync off. In Godot the per-box update runs in GDScript, which is how a Godot user would usually write it. Part of the gap comes from GDScript itself, not only from the renderer.

## Feature parity

| Area | NoirEngine | Godot 4.8 |
|---|---|---|
| Scenes | Plain text, one line per component, stable ids, live reload | `.tscn` text scenes and a visual editor |
| 2D physics | Rapier, deterministic across machines; bodies, box and ball colliders, sensors, contact events | Built in (Godot Physics 2D) |
| Text and UI | Built-in 5x7 pixel font for scores and labels; no UI widgets yet | Full UI system and fonts |
| Audio | None yet | Built in, with buses |
| Tooling for agents | No prompts, JSON logs, result file, replays with state hashes, control channel, MCP server, `noir exam` | CLI, headless mode and editor plugins; no built-in replay, state hash or agent control channel |
| Editor | None by design | Full editor |
