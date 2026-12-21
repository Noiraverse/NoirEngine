# NoirEngine vs Godot

The same exam items, run on the same machine. Godot's test projects live outside this repo in `Reference/godot-exam/`. Each one does what the matching `noir exam` item does.

Machine: Windows 11, NVIDIA GeForce RTX 4070 Ti SUPER (Vulkan).
Versions: NoirEngine v0.0.12 (release build), Godot 4.8-stable official (commit 6b1d9928d). Measured 2026-12-21.

## Results per item

| Item | NoirEngine | Godot 4.8 | Notes |
|---|---|---|---|
| speed.sprites: 8x8 boxes in a 320x180 world drawn at 640x360, most that hold 60 fps | 64,000 to 128,000 (128,000 sits right at 16.7 ms, so it varies between runs) | 32,000 (`draw_rect`) / 32,000 (MultiMesh) | Both double the count from 1,000 until the median frame takes over 16.7 ms. Godot took 27 ms a frame at 64,000. |
| core.determinism: same seed, same state hash | pass | no built-in state hash | Godot has no engine-level state hash to compare. |
| physics.box_stack, pyramid, ball_pit | pass: 0.01, 0.10 and 0.27 ms a step | not run yet | NoirEngine uses Rapier. The matching Godot scenes come next. |
| physics.determinism | pass: same hash on Windows debug, Windows release and Linux | not run yet | |
| games.* | not built yet | not run yet | Coming with each exam game. |

How the timing differs: NoirEngine times update plus draw plus waiting for the GPU, offscreen. Godot times the gap between frames in a 640x360 window with vsync off. In Godot the per-box update runs in GDScript, which is how a Godot user would usually write it. Part of the gap comes from GDScript itself, not only from the renderer.

## Feature parity

| Area | NoirEngine | Godot 4.8 |
|---|---|---|
| Scenes | Plain text, one line per component, stable ids, live reload | `.tscn` text scenes and a visual editor |
| 2D physics | Rapier, deterministic across machines; bodies, box and ball colliders, sensors, contact events | Built in (Godot Physics 2D) |
| Text and UI | None yet | Full UI system and fonts |
| Audio | None yet | Built in, with buses |
| Tooling for agents | No prompts, JSON logs, result file, replays with state hashes, control channel, MCP server, `noir exam` | CLI, headless mode and editor plugins; no built-in replay, state hash or agent control channel |
| Editor | None by design | Full editor |
