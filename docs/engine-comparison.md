# NoirEngine vs other engines

The same exam items, run on the same machine. Each engine's test project does what the matching `noir exam` item does. The projects for the other engines aren't in this repo, so these results can't be reproduced from it yet.

The numbers come from old NoirEngine versions, v0.0.14 and v0.0.31, and are due to be measured again.

Machine: Windows 11, NVIDIA GeForce RTX 4070 Ti SUPER (Vulkan).
Versions: NoirEngine v0.0.14 (release build), Godot 4.8-stable (commit 6b1d9928d), Bevy 0.20.1 with Avian 0.8.0 for physics, Fyrox 1.0.1. Measured 2026-12-21.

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
| games.* | 11 games built since this run | not run | not run | not run |

Each engine ran the same scene, the way a user of that engine would usually write it:
- Godot: GDScript for the box updates, Godot Physics 2D with default settings (Jolt is 3D only). Godot's stacks might hold with tuned solver settings, but these are the defaults a new project gets.
- Bevy: an ECS system for the box updates and one `Sprite` entity per box. Physics used Avian with default settings. Avian's ms-per-step is the whole Bevy app update (scheduling included), not only the solver.
- Fyrox: one `Rectangle` scene node per box, moved from the plugin each frame. Its physics wasn't run. Fyrox's 2D physics is Rapier, the same library NoirEngine uses, so it would mostly measure the same solver.
- NoirEngine's ms-per-step is the physics system alone, timed around the schedule.

Avian holds stacks firmer than NoirEngine at the moment (0.76 sinking against 1.93). Tuning Rapier's contact settings is a NoirEngine to-do.

Godot's physics ran headless with `--fixed-fps 60`, gravity 600 and 60 ticks a second. Its ms-per-step is wall time per frame, so it includes a little engine overhead beyond physics.

How the sprite timing differs: NoirEngine times update plus draw plus waiting for the GPU, offscreen. Godot, Bevy and Fyrox time the gap between frames in a 640x360 window with vsync off. In Godot the per-box update runs in GDScript, which is how a Godot user would usually write it. Part of the gap comes from GDScript itself, not only from the renderer.

## Six everyday costs

Measured 2026-12-22 on the same machine with NoirEngine v0.0.31, Godot 4.8-stable (zip and Steam copies), Bevy 0.20.1, Fyrox 1.0.1 and Rust 1.100.1. Each time is the best or typical of three runs. The Bevy and Fyrox projects are the sprite tests from the table above. For Godot it's the matching sprite project, with a "Windows Desktop" export preset added.

| Test | NoirEngine | Godot 4.8 | Bevy 0.20 | Fyrox 1.0 |
|---|---|---|---|---|
| Editor install size | No editor. `noir.exe` is 10.4 MB. Building games also needs the Rust toolchain (1.8 GB) | Zip editor: one 152 MB exe. Export templates add 1.35 GB (download). The Steam copy, templates included, takes 2.2 GB | No editor. Rust toolchain 1.8 GB, Bevy's crate sources 32 MB, and the project's build folder 2.5 GB | No editor installed (Fyrox has one, but it wasn't installed). Rust toolchain 1.8 GB, crate sources 11 MB, build folder 1.5 GB |
| Project open time | Game window to first frame: 0.5 to 0.6 s since v0.0.33 (1.2 to 1.4 s in v0.0.31) | Editor opens the project: 5.9 s (zip, 8.0 s the first time), 6.7 s (Steam). Game to first frame: 1.6 s from the editor binary, 1.5 s exported | Game window to first frame: 1.2 s | Game window to first frame: 0.7 s |
| Script compile time | Cold release build of a game, engine included: 95 s. After a code change: 2.4 to 2.6 s | GDScript has no separate build. A `--check-only` parse takes 0.7 s, about the same as starting the engine headless (0.8 s) | Cold release build: 489 s. After a code change: 11.6 to 17.2 s | Cold release build: 250 s. After a code change: 6.9 to 13.1 s |
| Project export time | `noir export`: 0.5 to 0.6 s | `--export-release`: 5.0 to 6.5 s (zip), 5.5 s (Steam) | No export step. The release build after a change is the export: 11.8 s | No export step. Release build after a change: 6.9 s |
| Project export size | 10.4 MB (exe plus scene) | 99.7 MB (exe) plus a 5 KB `.pck` | 84 MB exe | 42.9 MB exe plus a 1 MB `data` folder |
| Game FPS (sprite test, vsync off) | 10,000 sprites: 1.57 ms a frame (about 640 fps). 64,000 hold 60 fps | multimesh: 8,000 sprites 4.8 ms (about 210 fps), 16,000 sprites 9.0 ms (about 110 fps). 16,000 hold 60 fps in this run | 8,000: 2.8 ms (about 360 fps), 16,000: 4.2 ms (about 240 fps). 64,000 hold 60 fps | 2,000: 8.3 ms (about 120 fps), 4,000: 22.5 ms (about 44 fps). 2,000 hold 60 fps |

Notes on what each number means:

- NoirEngine has no editor by design, so "open time" for it and for Bevy and Fyrox is the time from launching a game to its first frame and exit. Godot's editor time is the closest match to "project open time". Its game-only times are listed too, so the engines can be compared like for like.
- The cold builds ran one after another, each into an empty target folder, with crates already downloaded (`--offline`). Bevy's cold build overlapped with a Godot export and two app installs, and Fyrox's with the installs, so both are a little slow. "After a code change" is a real edit for Bevy and Fyrox (the higher number) and a touched file (the lower one).
- NoirEngine's frame time is offscreen and includes the update. The others time the gap between frames in a 640x360 window. Godot multimesh reached 32,000 sprites at 60 fps in the first run (v0.0.14) and 16,000 in this one, so treat its numbers as varying about twofold between runs.
- v0.0.33 cut NoirEngine's open time from 1.2 to 1.4 s to 0.5 to 0.6 s, now ahead of Bevy (1.2 s) and Fyrox (0.7 s). Two changes did it. The window now asks only for Vulkan (Metal on macOS) and falls back to every backend when that finds no GPU. Asking DX12 and GL as well cost about 0.4 s. It also presents with Mailbox and paces frames to the display itself, because setting up Fifo took 0.3 s on this driver.

## Feature parity

| Area | NoirEngine | Godot 4.8 |
|---|---|---|
| Scenes | Plain text, one line per component, stable ids, live reload | `.tscn` text scenes and a visual editor |
| 2D physics | Rapier, deterministic across machines; bodies, box and ball colliders, sensors, contact events | Built in (Godot Physics 2D) |
| Text and UI | Built-in 5x7 pixel font, TrueType fonts, and three widgets: buttons, sliders and lists | Full UI system and fonts |
| Audio | Effects, looping music, WAV and Ogg Vorbis files, built-in synth sounds, volume, pan, and effects and music buses | Built in, with buses |
| Tooling for agents | No prompts, JSON logs, result file, replays with state hashes, control channel, MCP server, `noir exam` | CLI, headless mode and editor plugins; no built-in replay, state hash or agent control channel |
| Editor | None by design | Full editor |
