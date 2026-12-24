# The NoirEngine exam

`noir exam` measures NoirEngine against everything a production game engine needs. Every item has a fixed pass bar. An item for a feature that doesn't exist yet still appears on the scorecard and fails with "not built yet" plus what it needs, so the list doubles as the roadmap. When a feature lands, its item gets a real check.

```sh
cargo run --release -p noir_cli -- exam          # run everything
cargo run --release -p noir_cli -- exam --list   # print every item and its pass bar
cargo run --release -p noir_cli -- exam --only physics
```

The scorecard prints each item, a score per category, and the total. `exam-result.json` holds the same data for tools: status, metric, reason and run time per item, plus the category scores.

Run it as a release build. Speed items fail in a debug build, and their reason says so.

The items and their pass bars were written together with the engine, so a high score means that nothing broke and not that the engine is better than another. The numbers behind each item are from the version that added it, and newer ones are in the [changelog](../CHANGELOG.md). Rust limits such as the build time are for games in Rust. A game in Noira needs no build.

## How each category is measured

- **core**: the engine's own promises. The same seed must give the same state hash on every machine. A recorded replay must play back exactly, and a changed input must be caught at the frame it changed. A game driven over the control channel must equal the same inputs replayed. Headless screenshots must be pixel-identical for the same state. Scene edits reload live, and a broken edit keeps the old scene and names the line. Bad files get errors that name the line and the fix.
- **bench**: timed on this machine, with no window. A timed item that misses its bar runs once more and must meet the same bar; its metric then shows both runs, so a busy machine doesn't fail it but a slow engine still does. The score line says how many items passed only on that second run. An item that failed without measuring anything isn't run again. Entity update cost, frame time over 600 frames (median, 99th percentile, and hitches over twice the median), process start to exit, and binary size. Also draw calls, 2,000 physics boxes, 20,000 letters, memory and the time of a clean build.
- **speed**: the sprite stress test, bunnymark style. It doubles the sprite count until a frame takes longer than 1/60 s.
- **text**: a score line in the built-in font must light exactly the pixels the font defines.
- **physics**: fixed scenes with pass rules. A 10-box stack and a 210-box pyramid must stay standing for 10 s. 500 balls must settle in a pit with none escaping. Two runs must give the same hash. A ball at 6000 units/s must not skip through a thin wall (continuous collision), and sensors must report touches without blocking. Joints must hold a chain together, and rays must hit the nearest box.
- **audio**: the mixer renders offline, so the checks measure real samples. A WAV file, a built-in sound and looping music must all be audible. 64 explosions at once must stay under ±1. A sound panned hard left must be silent on the right, and muting the effects bus must leave the music. A ball that lands must log its hit sound once, at the same frame on two runs.
- **input**: an agent drives a scene over the control channel, the same path as real keys. Holding Left for 30 frames and Right for 10 must move a `Move` paddle exactly 20 units left; a Space tap must be pressed for one frame only; the mouse must arrive in world units. The recorded inputs must then replay to the same state hash.
- **2d**, **3d**, **ui**, **assets**: one item per feature. Each gets a deterministic check when built: a golden screenshot or hash, plus a replay where input or timing matters.
- **scenes**: load, save and load again must give the same world and the same text. A scene can include others, and a saved game must go on with the same hash. `scenes.noira` plays all eleven sample games with their rules in Noira.
- **agent**: what an AI agent needs to build games without an editor. `noir mcp` must complete the MCP handshake and list its tools. Three items track what a game costs an agent to build: every finished game under 200 non-blank lines of its own Rust, `docs/api.md` under 16 KB, and a rebuild under 10 s after a code change. [agent-cost.md](agent-cost.md) records each game's numbers. Saved screenshots of every game and the docs of the public functions are compared too.
- **stability**: 20,000 randomly mutated scene and replay files must produce errors, never a panic. The game must recover when the graphics card is lost. A run of one hour is separate, because it's too long for every exam.
- **platform**: the item for the operating system the exam runs on passes. Linux passes when the exam runs there, or when CI passed it for the commit that's checked out. CI only tests Linux for pull requests, once a week and when someone starts it by hand. Macs are paused, so they have no item for now. CI runs Linux without a window, so the windowed and GPU checks run only on Windows. Web and Android need their builds. Export needs a packaging command.
- **games**: each game is a crate in `games/<name>`, started with `noir new` and played through the control channel or MCP, the way an agent would build it. The exam builds it, plays its `exam.replay` headless, and passes when the replay's checkpoints match and every line of `exam.goal` is in the final state. Three screenshots of each are compared with saved ones. The 2D list follows the 20 Games Challenge. There are three 3D games.
- **prod**: what people need before they bet a project on the engine: a stability policy and semver from 1.0, a changelog, a runnable example per feature, and docs that work as written. An agent reads the docs in the repository, so the exam checks their examples rather than a published site.

## Items

The "Now" column is from v0.0.29 on Windows with an RTX 4070 Ti SUPER, release build. Timing items can flip between runs when the machine is busy; `bench.frame_time` is the one most likely to.

#### core

| Item | Pass bar | Now |
|---|---|---|
| `core.determinism` | Same seed, same state hash, on every machine | pass |
| `core.replay` | Recorded inputs replay; a changed input is caught at the right frame | pass |
| `core.control` | A driven session equals the same inputs replayed | pass (screenshot paths outside their folder, a web page's POST and a line over 1 MB are refused) |
| `core.screenshot` | Headless screenshots, same pixels for the same state | pass |
| `core.hot_reload` | Scene edits reload live; a broken edit keeps the old scene and says why | pass (an edit to the scene and an edit to a prefab it includes each reload it; a broken edit keeps the old scene and names line 3) |
| `core.errors` | Bad scene and replay files get errors that name the line and the fix | pass (and scenes that name a file outside their folder, through `..`, an absolute path, an include or a glTF buffer, are refused) |
| `core.cross_os` | CI's sample and physics hashes match on Windows and Linux for this commit | pass |
| `core.ecs_fuzz` | 100,000 random spawn/insert/remove/despawn steps match a simple reference model | pass (100,000 random operations, many on stale handles and reused slots, agree with a plain map at every step and in 100 full comparisons) |

#### bench

| Item | Pass bar | Now |
|---|---|---|
| `bench.entities` | 100,000 moving entities update in under 2 ms a frame | pass |
| `bench.frame_time` | 10,000 sprites for 600 frames: p99 under 16.7 ms, under 1% hitches | pass |
| `bench.startup` | Headless start to exit in under 500 ms | pass |
| `bench.binary_size` | The noir binary is under 30 MB | pass |
| `bench.open_time` | A game opens its window and shows its first frame in under 1 s | pass: 0.49 to 0.6 s |
| `bench.export` | `noir export` packages a finished game in under 60 s, under 30 MB | pass |
| `bench.draw_calls` | 10,000 sprites over 8 textures draw in 16 batches or fewer | pass (1 batch: every image shares a texture atlas; 48 pixel probes at sprite edges and sheet cells match) |
| `bench.particles` | 100,000 particles update and draw at 60 fps | pass (101,666 live, 10.5 ms a frame on an RTX 4070 Ti SUPER) |
| `bench.physics_bodies` | 2,000 dynamic boxes step in under 4 ms | pass (2,000 boxes falling into a pit and piling up: median step 2.8 ms, 95th percentile about 4.6 ms) |
| `bench.text_glyphs` | 20,000 glyphs on screen at 60 fps | pass (1.9 ms a frame with one line changing each frame; each glyph is one sprite cut from a font sheet in the atlas. Drawn as pixel runs, it took 12.9 ms) |
| `bench.memory` | Memory stays flat (within 1%) over 10,000 spawn/despawn cycles | pass (`noir` counts its live heap bytes; 10,000 cycles of 50 entities, half of them physics bodies, leave the heap where it was after 1,000) |
| `bench.compile_time` | A clean release build of a game takes under 2 minutes on this machine | pass (114 to 116 s into an empty target folder; the time is kept with a hash of Cargo.lock and measured again when the dependencies change) |

#### speed

| Item | Pass bar | Now |
|---|---|---|
| `speed.sprites` | Sprite stress (bunnymark-style): sprites at 60 fps | pass |

#### text

| Item | Pass bar | Now |
|---|---|---|
| `text.render` | Text draws in the built-in font, pixel for pixel | pass |

#### physics

| Item | Pass bar | Now |
|---|---|---|
| `physics.box_stack` | A stack of 10 boxes settles and stays standing | pass |
| `physics.pyramid` | A 20-row box pyramid settles without collapsing | pass |
| `physics.ball_pit` | 500 balls fall into a pit and come to rest | pass |
| `physics.determinism` | Two physics runs give identical state hashes | pass |
| `physics.ccd` | A ball at 6000 units/s doesn't pass through a thin wall | pass |
| `physics.sensors` | Sensors report touches and don't block | pass |
| `physics.joints` | Revolute, prismatic and fixed joints hold a hanging chain of 20 links | pass (a kicked 20-link chain keeps every pivot within 0.4 units after 10 s, a slider stops at its rail limit, a welded box stays put, and runs repeat bit for bit) |
| `physics.queries` | Raycasts and shape casts return the nearest hit, deterministically | pass (1,000 rays and 1,000 box casts among 60 boxes all match an exact slab test, and a rebuilt world answers identically) |

#### 2d

| Item | Pass bar | Now |
|---|---|---|
| `2d.textures` | PNG sprites load from a scene file and draw pixel-exact (nearest filtering) | pass (a 4x4 image and one sprite-sheet cell, all 3,200 covered pixels match their texels) |
| `2d.rotation` | Sprites draw rotated by their Angle | pass (bars turned 0, 90 and 45 degrees cover exactly their turned rectangles, edge pixels aside) |
| `2d.tilemap` | A 256x256 tilemap from a text file draws at 60 fps, with per-tile collision | pass (56,175 tiles drawn in 5.1 ms; 10,000 collision probes all match) |
| `2d.animation` | Sprite-sheet animation plays at its frame times and is deterministic in replays | pass (a looping and a one-shot animation show the right cell on all 60 frames; two runs end in the same state) |
| `2d.camera` | A follow camera with bounds, zoom and screen shake, same output in replays | pass (the view catches its target, stops at the bound, shakes by up to the set amount and settles, and a second run gives the same views) |
| `2d.particles` | Particle emitters with lifetime, velocity, color over life | pass (one particle's path, its color halfway through its life, when it dies, and a steady emitter's rate) |
| `2d.lighting` | Point lights with falloff over sprites | pass (a white and a red light on a white floor match ambient plus (1 - d/r)² within 2 sRGB steps) |
| `2d.layers` | Draw order by layer and y-sort | pass (a higher layer, a lower y-sorted sprite, and the later entity each draw on top where squares overlap) |

#### 3d

| Item | Pass bar | Now |
|---|---|---|
| `3d.meshes` | A glTF mesh loads and draws with a perspective camera | pass (one glTF square at two depths: 63 and 32 pixels wide, as perspective predicts; a cube with `Scale x=3 z=5` looks 2.98 times as wide as tall) |
| `3d.pbr` | Metallic-roughness PBR materials match the glTF spec's BRDF, as the sample viewer implements it, within a small tolerance | pass (60 points on four spheres, plastic and metal, glossy and rough, are within 1 step of the BRDF computed on the CPU) |
| `3d.lights` | Directional, point and spot lights | pass (a red point light fades to black at its range, a green spot lights a 62 px circle and nothing outside its cone, and the sun alone lights the floor white) |
| `3d.shadows` | Shadow maps with cascades for the directional light | pass (cubes at 9, 21 and 58 m, one per cascade, each cast a shadow: floor 149 in shadow against 231 in sun) |
| `3d.skybox` | Skybox and image-based lighting | pass (a blue-over-red gradient and a green-over-magenta image both show behind a white ball and tint its top and bottom to match) |
| `3d.instancing` | 100,000 instanced cubes at 60 fps | pass (100,160 cubes, each its own entity, 6 to 9 ms a frame) |
| `3d.culling` | Frustum culling: off-screen objects cost no draw calls | pass (of 10,000 cubes seen from the middle of their grid, 2,584 are drawn, 1,035 more go only into the shadow map, and none of the 2,582 with a corner on screen is culled; a cube above and behind the camera still shadows the ground in the middle of the picture, at 50% of its lit brightness) |
| `3d.lod` | Level-of-detail switching by distance | pass (a sphere with a cube LOD at 20 m draws as a sphere from 10 m and as a cube from 30 m) |
| `3d.skinning` | A skinned glTF model plays its animations | pass (a two-joint bar built in code: upright at the start, bent left or right by two clips, and halfway once a looping clip wraps) |
| `3d.post` | HDR, tone mapping, bloom and anti-aliasing (FXAA or MSAA) | pass (two spheres lit 4x apart clip to 255 and 255 without it, 245 and 253 with; bloom lifts the background beside the bright one from 0 to 61; MSAA gives 20 colors around a tilted cube against 4) |
| `3d.physics` | 3D box stack and ball pit pass like the 2D ones, deterministically | pass (10 cubes stand within 2.4 cm for 10 s; 500 balls settle in the pit, all inside, 0.4 ms a step; two runs hash the same) |
| `3d.camera` | Orbit and first-person cameras | pass (an orbit camera following an entity and a first-person camera end where 200 frames of held actions put them, the same on every run) |

#### audio

| Item | Pass bar | Now |
|---|---|---|
| `audio.play` | Sound effects and looping music play from WAV files and built-in synth sounds | pass |
| `audio.log` | Every sound played is logged by frame, the same on every run, so tests can check it | pass |
| `audio.mixing` | Volume, pan and buses, and 64 loud sounds at once without clipping | pass |

#### input

| Item | Pass bar | Now |
|---|---|---|
| `input.keyboard` | Keys bound in the scene reach game logic as actions (press, hold, release) and replay | pass (Escape and F1 bound to actions act without quitting, `Quit` ends the game, and an unbound Escape still quits) |
| `input.mouse` | Mouse position in world units and mouse buttons reach game logic and replay | pass (a sprite drawn with a zoomed, offset camera in 640x360, 1200x300 and 300x600 windows maps from its pixels back to its world position, within a world unit, the way the window maps the cursor) |
| `input.gamepad` | Gamepad buttons and sticks, recorded in replays | pass (PadA fires its action, the left stick steers a `Move` paddle at half speed to the expected spot, and the recording replays to the same hash; the window reads real pads with gilrs) |
| `input.rebinding` | Players rebind actions; the bindings save and load | pass (a rebind from the game and one over the control channel both act at once and come back when the scene loads again; a bad bindings file is a clear error, and a stale one still loads) |

#### ui

| Item | Pass bar | Now |
|---|---|---|
| `ui.widgets` | Buttons, labels, sliders and lists that work with mouse, keyboard and gamepad | pass (Enter presses a button, PadDown and PadRight move to a slider and nudge it, Right nudges it again, the mouse drags it, clicks a list row and the button, and Up steps through the list; the recording replays to the same state and the focused button draws its outline) |
| `ui.layout` | Anchored layout that keeps working at 4:3, 16:9 and 21:9 | pass (four anchored boxes sit at their edges at 480x360, 640x360 and 840x360; a world square stays square and where the moved camera puts it) |
| `ui.fonts` | TTF fonts with fallback for missing characters | pass ("ABZ" in a generated font that has only A and B: A and B draw from the font at the expected pixel sizes, Z from the pixel font, all on one baseline; a missing or broken font file stops the load with its name) |

#### assets

| Item | Pass bar | Now |
|---|---|---|
| `assets.png` | PNG images load with clear errors for bad files | pass (a good PNG loads; a renamed JPEG, a cut-off file, an empty file and a 5000-pixel-wide image each stop the load with an error naming the file and the fault) |
| `assets.gltf` | glTF 2.0 sample models load | pass (Box, BoxTextured, Duck, CesiumMan, Fox, BrainStem and DamagedHelmet from `sh tools/fetch-gltf-samples.sh` each load and cover at least 1% of a framed shot, skinned ones in their rest pose; the Duck's PNG texture turns it yellow, the JPEG textures of CesiumMan and the DamagedHelmet take away their white, and the 12-triangle BoxTextured shows its logo's sharp edges, which only per-pixel sampling draws; a Draco-compressed box fails naming `KHR_draco_mesh_compression`) |
| `assets.audio` | WAV and OGG files load | pass (a WAV and a 440 Hz Ogg Vorbis tone load from `sounds/` and play; the Ogg decodes to 0.50 s at 439 Hz, and a cut-off Ogg is an error naming the file) |
| `assets.hot_reload` | Images and sounds reload when their files change | pass (a PNG saved blue draws blue on the next frame and a WAV saved longer plays longer, with the scene still running) |

#### scenes

| Item | Pass bar | Now |
|---|---|---|
| `scenes.round_trip` | Load, save and load again give the same world and text | pass |
| `scenes.prefabs` | A scene can include another scene and override fields | pass (three entities from two prefabs, one nested, keep each prefab field they don't override; an include loop and a missing file are errors) |
| `scenes.save_game` | A running game saves and loads mid-play, and the hash matches | pass (saved at frame 120 with physics bodies, an unnamed entity and a freed slot; the loaded world hashes the same and still matches 240 frames later; a 3D scene saved mid-fall matches too) |
| `scenes.noira` | Games in Noira match their recordings, exported or not | pass (all 11 sample games, on every state hash in the recordings; Flappy, Swarm and Asteroids as exports, the others in `noir run`) |

#### agent

| Item | Pass bar | Now |
|---|---|---|
| `agent.mcp` | `noir mcp` does the MCP handshake and lists its tools | pass |
| `agent.game_size` | Every finished exam game is under 200 non-blank lines of its own Rust | pass |
| `agent.api_size` | docs/noira.md is under 12 KB (about 3,000 tokens) and docs/api.md under 16 KB | pass |
| `agent.rebuild` | After a code change, a game rebuilds in under 10 s | pass |
| `agent.golden_images` | Every exam game has golden screenshots that a run compares against | pass (8 games, 3 screenshots each from the exam replay; up to 0.5% of pixels may differ by more than 8 per channel, for other GPUs. A swapped image fails with 8.6% different) |
| `agent.docs` | Every public API item has docs, and docs/api.md covers every component and command | pass (all six library crates deny `missing_docs`, so an undocumented public item fails the build; the API guides and the guide's control-channel table name all 39 components, 5 CLI commands and 16 control commands) |

#### stability

| Item | Pass bar | Now |
|---|---|---|
| `stability.fuzz` | 20,000 mutated scene and replay files: no panics | pass |
| `stability.soak` | A one-hour run keeps memory flat and frame time steady | fail, being rerun (run with `NOIR_SOAK=1`; other runs report the kept result while it's at most 50 commits old. Each minute it logs the median and p99 frame time and how much CPU other processes used, to `target/exam-soak-minutes.txt`. It passes when the heap stays within 1% and, in the quietest late minute against the quietest early minute, both the median and the p99 stay within 25% plus 0.5 ms. The quietest minute is the one where other processes used the least CPU. It also prints the p99 over each whole window. Until v0.0.142 it compared each window's average p99, which a busy PC could fail on its own. The result names the commit noir was built from, so it can run on another PC with only noir.exe. The last run, 60 minutes and 6.8 million frames of spawning, despawning, physics and drawing, kept the heap flat at 4.82 MB, +0.02%, but its p99 frame time rose from 2.01 ms early to 6.14 ms late, with other work on the PC; the run before passed) |
| `stability.gpu_loss` | Losing the GPU or minimizing the window recovers without a crash | pass (offscreen, drawing after the device is destroyed returns an error and `recover` draws the same frame again; in a window, `NOIR_LOSE_GPU_AT=30` and `NOIR_MINIMIZE_AT=30` each lose the GPU or minimize for half a second, and the game recovers and runs to frame 120) |

#### platform

| Item | Pass bar | Now |
|---|---|---|
| `platform.windows` | `noir run` and the exam work on Windows | pass (scenes with a `window` line open a titled 640x360 window without vsync, and a fullscreen one) |
| `platform.linux` | `noir run` and the exam work on Linux | pass |
| `platform.web` | Games build for the web and run in a browser | pass (`tools/build-web.sh` builds the player for the sample, `noir export --web` builds each of the 11 exam games with its own code, and headless Edge or Chrome plays all 12; their frame-120 state hashes match native runs) |
| `platform.android` | Games build an APK that runs on a device | pass (all 11 exam games' APKs, about 12 MB each, reach their native frame 120 hashes on the Android 37 emulator; the check uses only an emulator, never a connected phone, runs with `NOIR_ANDROID=1`, and other runs report the kept result while it's at most 50 commits old) |
| `platform.export` | `noir export` packages a game for each platform | pass (the first exam game exports for the desktop and runs, its web export plays in Edge with no URL parameters and matches the native hash, and the Android exports are the ones `platform.android` ran) |

#### games

| Item | Pass bar | Now |
|---|---|---|
| `games.pong` | Pong: win a match to 5 against the computer | pass |
| `games.flappy` | Flappy-style: pass 10 pipes | pass |
| `games.breakout` | Breakout: clear all 60 bricks | pass |
| `games.runner` | Jetpack-style runner: travel 1000 units | pass |
| `games.invaders` | Space Invaders-style: clear the first wave | pass |
| `games.frogger` | Frogger-style: get a frog home | pass |
| `games.asteroids` | Asteroids-style: clear the first field | pass |
| `games.platformer` | Platformer: reach the goal flag | pass |
| `games.platformer_3d` | 3D platformer: reach the goal | pass (Block Hop: the replay hops five floating blocks to the gold one with no falls, in 290 frames) |
| `games.kart` | Kart racer: finish 3 laps | pass (Loop: the replay drives three laps of a square track through its four gates in order, in 1,957 frames) |
| `games.arena` | FPS arena: clear a wave of bots | pass (Ring: the replay turns to each bot and fires, clearing all six at full health in 316 frames) |

#### prod

| Item | Pass bar | Now |
|---|---|---|
| `prod.semver` | A written API stability policy and semver from 1.0 | not built |
| `prod.changelog` | A changelog entry for every release | pass (every `vX.Y.Z:` commit in the git history has a `## vX.Y.Z` entry in CHANGELOG.md) |
| `prod.examples` | A runnable example for every feature | pass (19 scenes in `examples/` use every built-in component, and each runs 120 frames headless) |
| `prod.agent_docs` | The docs work as written: every scene and replay example loads, every Rust example compiles, every component, control command and prelude item is named, and docs/README.md links every page | pass (13 pages, 3 scene and replay examples, 6 Rust examples built as one crate against the engine) |
