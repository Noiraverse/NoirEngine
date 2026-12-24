# Using NoirEngine

How to run, test, drive and export games. The [README](../README.md) has the overview, and [api.md](api.md) is the reference for writing scenes and game code.

## Installing and running the sample

You need Git and a recent stable [Rust toolchain](https://rustup.rs). On Windows, Rust also needs the Visual Studio C++ build tools, which its installer offers to set up. On Debian or Ubuntu, install a C compiler and the sound and gamepad headers first, or the build stops:

```sh
sudo apt install build-essential pkg-config libasound2-dev libudev-dev
```

If you can't install `libasound2-dev` and `libudev-dev`, or the machine has no sound or gamepads, build without both: add `--no-default-features` to the `cargo install` line below. Everything else works the same, screenshots, replays, exams and web exports included. Games made with that `noir` build without the packages too. To get sound and gamepads back in such a game later, remove `default-features = false` from its `Cargo.toml`.

Get the engine and install the `noir` command:

```sh
git clone https://github.com/Noiraverse/NoirEngine
cd NoirEngine
cargo install --locked --path crates/noir_cli
```

Keep the folder, because new games build against it. If you move it, run the install again. Then play the built-in sample:

```sh
noir run --seed 42
```

This opens a window with colored boxes bouncing around at a fixed 60 Hz. Press R to reverse them, S to spawn one and D to despawn one. Esc quits. Add `--record run.txt` to save what you pressed as a replay.

Without a window:

```sh
cargo run -p noir_cli -- run --headless --frames 600 --seed 42 --dump
```

This runs 600 steps, prints the final world state as sorted text, and prints its hash. The same seed and frame count always give the same hash.

Every run is built for scripts and AI agents. `noir` never asks questions. It logs JSON lines to stderr (or to `--log FILE`) and writes `noir-result.json` (or `--result FILE`) with the status, exit code, reason, seed, frame count, final hash and a state hash every 60 frames. Exit codes are 0 for pass, 1 when a replay diverges, 2 for bad usage or a bad input file, and 3 when no window or GPU is available.

## Scenes and game folders

A scene is a plain text file that you, or an agent, can read, write and diff:

```text
noir-scene 1
view 320 180
clear #101018

[ball]
Position x=160 y=90
Velocity x=70 y=45
Sprite w=6 h=6 color=#f2d16b
```

`noir new pong` creates a game crate: a starter `main.scene`, a `src/main.rs` for the game's own systems, and a `Cargo.toml`. `noir export pong` builds it in release mode and copies the executable, its scenes and its assets into `pong/dist`, leaving out code, replays and scripts, ready to zip and hand to someone. `cargo run --release --manifest-path pong/Cargo.toml -- run` plays it with its code. `noir run --scene pong` plays the scene alone, without that code, and says so. The game's binary takes every `noir` command, so headless runs, replays, the control channel, MCP and the exam all work on it. `noir new pong --noira` makes a game with its rules in [Noira](noira.md) instead, which `noir run --scene pong` plays without building anything. In a window, saving the file reloads the scene straight away. A broken save logs the error and keeps the old scene running. `--headless`, `--screenshot`, `--control` and `--record` all work with scenes too.

`bind jump Space W` lines at the top of a scene turn keys and mouse buttons into actions, and `Move` steers an entity with them. Replays record every press and release. Give an entity a `Body` and a `Collider` and it falls, collides and bounces. Add `HitSound sound=hit` and it makes a sound when it lands; six sounds are built in, and WAV files in a `sounds/` folder add more. Headless runs list every sound in the result file, so tests can check them. Physics runs on [Rapier](https://rapier.rs) with its cross-platform determinism mode on, so a physics replay gives the same state hash on every machine.

`examples/` holds small scenes and games, 41 in all, and together they use every built-in component. Each one runs with `noir run --scene examples/NAME`, and its first lines say what it shows and which keys it uses: `sprites`, `physics`, `arcade`, `camera`, `lights`, `particles`, `tilemap`, `sprite_sheet`, `menu`, `scene3d`, `physics3d`, `character`, `walk`, `skinned`, `chase`, `volley`, the small [Noira](noira.md) games `coins`, `aim`, `climb`, `shards`, `dig`, `blocks`, `towers`, `sneak`, `range`, `crypt`, `beacon`, `story`, `lantern` and `slimes`, and the sample games in Noira: `pong`, `breakout`, `flappy`, `runner`, `swarm`, `frogger`, `asteroids`, `platformer`, `platformer_3d`, `kart` and `arena`.

[docs/api.md](api.md) is the short guide for agents. It covers the scene format, the components, the commands and the Rust API. [docs/api-2d.md](api-2d.md) adds the 2D camera, lights, particles and tilemaps, [docs/api-3d.md](api-3d.md) covers 3D scenes, and [docs/api-input.md](api-input.md) covers keys, the mouse and rebinding.

## Screenshots

Headless runs can save PNGs without opening a window, so an agent can look at what it built:

```sh
cargo run -p noir_cli -- run --headless --frames 600 --screenshot 0:start.png --screenshot 600:end.png
```

`FRAME:PATH` saves the state after that many frames, and frame 0 is the start. Each screenshot is 640x360 and is listed in the result file with a pixel hash. Pixel hashes repeat on the same machine, but different GPUs and drivers can produce slightly different pixels. Compare them only between runs on one machine. State hashes are the cross-machine check. Rendering only reads the world, so it never changes them.

With no hardware GPU, `noir` falls back to a software one: WARP on Windows, or Mesa's lavapipe on Linux (`sudo apt install mesa-vulkan-drivers`).

### The debug view

F3 in a window opens a view of what the engine sees, and closes it again. `noir run --debug` starts with it open. Each collider has an outline, with the thing's name over it:

| Color | What it is |
|---|---|
| Green | A dynamic body |
| Blue | A kinematic body |
| Gray | A fixed body, or the edge of solid tiles |
| Yellow | A sensor |
| Red | A collider without a `Body`, so nothing can touch it |
| Purple | A sprite without a collider, or a cross where a named thing has neither |

Numbers stand in the bottom left corner: the frame, how many things and bodies there are, frames per second, the longest frame of the last half second, how long the drawing took on the processor, and the systems that take the most time in a step.

The view also works in pictures, which helps an agent to see why something doesn't touch: add `--debug` to `--screenshot`, or send `{"cmd":"screenshot","path":"a.png","debug":true}`. Pictures leave the times out, so they stay the same in every run. The view only reads the game, so state hashes don't change either.

A game that binds F3 keeps the key for itself. An exported game that is started with a double-click has no debug view.

## Inputs and replays

Inputs are plain text, one line per action:

```text
noir-replay 1
seed 42
frames 600
input 100 reverse
input 250 spawn
```

The sample understands `reverse`, `spawn` and `despawn`. Run a script and record the result:

```sh
cargo run -p noir_cli -- run --headless --replay script.txt --record run.txt
```

`run.txt` gets the same inputs plus a `checkpoint FRAME HASH` line every 60 frames (change it with `--checkpoint-every N`). Replaying it checks each checkpoint and stops at the first one that doesn't match, naming that frame and the last one that did:

```sh
cargo run -p noir_cli -- run --headless --replay run.txt
```

## Driving a game from an agent

`--control ADDR` lets a script or AI agent drive a running game over TCP. It listens only on loopback addresses such as `127.0.0.1:7777`, since there's no password. Port 0 picks a free port, and the address is logged as the `control` event. A connection that starts like an HTTP request, as a web page's `fetch` to the port would, is closed before any of it runs, and a request line over 1 MB closes the connection too.

```sh
noir run --headless --control 127.0.0.1:7777 --seed 42 --record run.txt
```

Send one JSON object per line and get one JSON reply per line. Every reply has `ok`, and failures add an `error` that says what to do.

| Request | What it does |
|---|---|
| `{"cmd":"press","key":"Space"}` | Taps a key through the scene's `bind` lines, the same as in the window: down this frame, up the next. Keys use the names in [api-input.md](api-input.md#bindings-and-actions), such as `A`, `7`, `Space`, `Left`, `Escape` or `PadA`. `{"action":"jump"}` taps an action instead, and `{"button":"play"}` presses the menu button with the id `play`. In the built-in sample, R, S and D reverse, spawn and despawn. `hold` and `release` do one half each. |
| `{"cmd":"spawn"}`, `{"cmd":"despawn"}` | Queues that action |
| `{"cmd":"step","frames":N}` | Runs N frames. The game must be paused, and headless controlled games always are. Add `"watch":["ball","paddle"]` to get those entities' position and velocity in the reply, so a bot needs one request per frame. `"hero.Transform"` or `"score.Counter"` in that list gives all fields of a component, built-in or the game's own. What isn't there is `null`. |
| `{"cmd":"pause"}`, `{"cmd":"resume"}` | Pauses or resumes a window's real-time clock |
| `{"cmd":"touch","phase":"start","x":590,"y":310}` | A finger comes down (`start`), slides (`move`) or lifts (`end`), in pixels of a 640x360 screenshot ([touch](api-input.md#touch)) |
| `{"cmd":"profile"}` | Average and longest time of each system, slowest first. The first call starts the timing |
| `{"cmd":"state"}` | Frame, state hash, entity count and the full world dump |
| `{"cmd":"query","component":"Text"}` | Every entity with that component, built-in or the game's own: its `entity`, its scene `id` and its fields as a scene file names them |
| `{"cmd":"screenshot","path":"a.png"}` | Saves a 640x360 PNG in the game's own `noir-shots-<process id>` folder in the system temp folder and returns its full path and pixel hash. The name must stay inside that folder. `"debug":true` draws the [debug view](#the-debug-view) over it |
| `{"cmd":"result"}` | Checkpoints and the inputs sent so far |
| `{"cmd":"quit"}` | Ends the game, which writes its result file and recording |

The channel can't change a component, because a recording holds inputs only and would then play differently. To try other values, change the scene file: it reloads while the game runs in a window.

Inputs land on the frame named in the reply and are recorded with `--record`, so a driven session replays headless with the same hashes. Without `--headless`, the same channel drives a real window.

### MCP server

`noir mcp` serves these commands as MCP tools over stdio: `noir_launch`, `noir_connect`, `noir_press`, `noir_step`, `noir_pause`, `noir_resume`, `noir_state`, `noir_query`, `noir_spawn`, `noir_despawn`, `noir_screenshot` (which returns the PNG as an image), `noir_result` and `noir_quit`. The files `noir_launch` reads and writes (`scene`, `replay`, `record` and `result`) must be inside the folder `noir mcp` runs in, so an agent misled by a scene or a web page can't reach other files on the machine. Build it once with `cargo build -p noir_cli`, then add it to your agent's MCP settings. Most agents read a project's `.mcp.json`:

```json
{
  "mcpServers": {
    "noir": { "command": "/path/to/NoirEngine/target/debug/noir", "args": ["mcp"] }
  }
}
```

## Web and Android

`crates/noir_player` plays a game in a browser or on Android. It runs the same fixed 60 Hz loop as `noir run`, so a scene reaches the same state hashes as it does on the desktop.

In the browser it draws with WebGPU, or with WebGL2 when WebGPU isn't available. To build it you need the wasm target and `wasm-bindgen-cli` at the version in `Cargo.lock`:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
sh tools/build-web.sh
```

Then serve the `web` folder (for example `python -m http.server -d web`) and open it. Without parameters the page plays the built-in sample. `?scene=path/to/game.scene` plays a scene file served from the same place, and `?seed=7` changes the seed. The page logs a state hash to the console every 60 frames, so an agent can compare a browser run with a headless one.

Keys R, S and D work as on the desktop. On a touch screen, tap the left, middle or right third of the screen for reverse, spawn and despawn.

On Android the player opens as a native activity, draws with Vulkan and plays the sample. Building it needs the Android SDK, the NDK (r28c works) and `cargo-apk`. cargo-apk only accepts SDK platforms the NDK knows about, so with r28c install platform 35 (the target SDK in `crates/noir_player/Cargo.toml`):

```sh
cargo install cargo-apk
rustup target add aarch64-linux-android
# ANDROID_HOME and ANDROID_NDK_ROOT point at the SDK and NDK; keytool comes from JAVA_HOME.
cargo apk run -p noir_player --lib --target aarch64-linux-android
```

The player writes its state hashes to logcat under the tag `noir` (`adb logcat -s noir`).

`noir export GAME --web` and `noir export GAME --android` package one game for those players: a folder with `index.html`, the player and the game's `main.scene`, ready to put on any static web host, or one APK for phones and the x86_64 emulator, signed with the SDK's debug key so it can be sideloaded. Export finds the SDK, the NDK and Android Studio's Java on its own when `ANDROID_HOME`, `ANDROID_NDK_ROOT` and `JAVA_HOME` aren't set. The game's own Rust code goes in too: export writes a small crate in `target/player/GAME` that compiles everything in the game's `src` folder against the player, which stands in for `noir_cli`, so the same `GameDef` code runs unchanged. Keys work as the scene binds them. On a touch screen the game gets [touch controls](api-input.md#touch). Levels, prefabs, tilemaps, images, fonts, models and sounds in the game's folder are built into the player, so they add to the page's download. In a browser, sound starts at the first key press, click or tap. A `noir` from a release doesn't build anything for a web export of a game whose rules are all in Noira ([how that works](noira.md)): the rules and the files are then beside the page.

The physics tests pin one ball-pit hash, which every platform must reproduce. To check it under WebAssembly, run the tests through Node's WASI support:

```sh
rustup target add wasm32-wasip1
CARGO_TARGET_WASM32_WASIP1_RUNNER="node --no-warnings $PWD/tools/wasi-run.mjs" cargo test -p noir_physics --target wasm32-wasip1
```

On Android, build the test binary with the NDK's clang as the linker (`CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER`), then push it to `/data/local/tmp` with `adb` and run it there.

## The exam

`noir exam` checks the engine against everything a production engine needs and prints a scorecard by category. It also writes `exam-result.json` with a status, metric and reason for each item. Run it as a release build so the speed items mean something:

```sh
cargo run --release -p noir_cli -- exam
```

Each exam game keeps screenshots of its first, middle and last replay frame in its `golden/` folder, and the exam compares fresh ones against them. When a change to a game's look is meant, run the exam with `NOIR_BLESS=1` to write new ones, then look at them before committing.

| Category | Score | What's in it |
|---|---|---|
| core | 8/8 | determinism, replay, control channel, screenshots, live reload, error messages, ECS model test, and matching hashes on Windows and Linux in CI |
| bench | 12/12 | 100,000 moving entities (0.28 ms a frame), 10,000 sprites over 8 images in one draw call, 20,000 text glyphs (1.7 ms a frame), 2,000 physics boxes (3.1 ms a step), flat memory over 10,000 spawn and despawn cycles, a clean release build of a game (115 s), 100,000 particles (6.4 ms a frame), frame time (p99 2.3 ms with 10,000 sprites), startup (18 ms), binary size (16.3 MB), export (0.6 s, 16.3 MB), a game window's first frame (about 0.51 s) |
| speed | 1/1 | sprite stress: 32,000 to 128,000 sprites at 60 fps on an RTX 4070 Ti SUPER, depending on the run |
| text | 1/1 | the built-in pixel font, checked pixel for pixel |
| physics | 8/8 | box stack, pyramid, ball pit, determinism, fast-moving objects, sensors, raycasts and box casts, and revolute, prismatic and fixed joints |
| 2d | 8/8 | PNG images and sprite sheets draw texel for texel, sprites turn by their `Angle` and draw in `Layer` order with optional y-sorting, a `Camera2d` follows a target with zoom, bounds and replayable screen shake, point lights shade sprites and tiles, `Animation` plays sheet cells at set frame times, and particle emitters pass. Tilemaps pass: a 256x256 map from a text file draws in about 5 ms a frame, with per-tile collision. |
| 3d | 12/12 | The 3D renderer is started: glTF models (skinned ones play their animations) and built-in cube, sphere and plane meshes with metallic-roughness PBR materials, frustum culling and distance LOD, a perspective camera with orbit and first-person controls, a gradient or image sky that also lights the scene, a sun with cascaded shadows plus up to 8 point and spot lights, optional HDR, bloom, ACES tone mapping and 4x MSAA, and deterministic 3D physics on Rapier 3D. 100,000 cubes, each its own entity, draw in about 9 ms a frame with shadows. |
| audio | 3/3 | sound effects, looping music that fades from one track to the next, WAV files, built-in synth sounds, a per-frame sound log, volume, pan, buses, and 64 loud sounds without clipping |
| input | 4/4 | key bindings in scenes, press, hold and release, the mouse in world units, gamepad buttons and sticks, all recorded in replays, and player rebinding that saves |
| ui | 3/3 | buttons, sliders and lists that work with the mouse, keyboard and gamepad, TrueType fonts that fall back to the pixel font for missing characters, and HUDs anchored to the screen edges at 4:3, 16:9 and 21:9, with the view fitted to the window instead of stretched |
| assets | 4/4 | PNG loading that names the file and the fault (a JPEG in disguise, a cut-off file, an image over 4096 pixels), seven Khronos glTF sample models, WAV and Ogg Vorbis sounds, and images and sounds that reload while the game runs |
| scenes | 3/3 | save and load round trip, prefab includes with field overrides, and mid-play save games |
| agent | 6/6 | the MCP server, golden screenshots for every exam game, docs on every public API item, and what a game costs an agent: game size, API guide size, rebuild time (see [agent-cost.md](agent-cost.md)) |
| stability | 2/3 | 20,000 mutated files without a panic and recovery from a lost GPU or a minimized window; the hour-long soak kept memory flat but failed on frame time in its last run and is being rerun |
| platform | 6/6 | Windows; all 11 exam games in a headless browser and as APKs on the emulator, matching native state hashes; `noir export` for all three; and Linux and macOS, built and tested in CI without a window |
| games | 11/11 | All eight 2D games pass: Pong, Flappy, Breakout, Runner, Swarm (Space Invaders-style), Crossing (Frogger-style), Drift (Asteroids-style) and Climb (a platformer). In 3D, Block Hop (a platformer), Loop (a kart racer) and Ring (an FPS arena) pass |
| prod | 3/4 | a [changelog](../CHANGELOG.md) entry for every release, checked against git, and an example scene for every built-in component in `examples/`, and docs whose examples all load and compile; a stability policy to come |

A failing item names the feature it's missing, so the scorecard is also the to-do list. [docs/exam.md](exam.md) has every item's pass bar and how it's measured; `noir exam --list` prints them too. `--only physics` runs just one area. The exit code is 0 only when every item passes.

## Layout

- `crates/noir_core`: deterministic ECS (entities, components, fixed-step schedule, seeded RNG, state dump and hash), the built-in 2D components, the `scene` text format and the sound request log (`audio`). Systems queue spawns and despawns with `World::defer`, and the schedule applies them after each system in the order they were queued. The `replay` module holds the input format and checkpoint runner.
- `crates/noir_physics`: 2D and 3D physics on Rapier. It syncs `Body` and `Collider` components with Rapier every frame and writes contacts to a `Contacts` resource.
- `crates/noir_audio`: sound. A software mixer with built-in synth sounds, WAV and Ogg Vorbis loading, volume, pan, effects and music buses, and a limiter, plus live output through cpal. It renders offline too, so tests check real samples.
- `crates/noir_render`: the 2D sprite renderer, built on wgpu with WGSL shaders. It packs every image into one texture atlas so sprites draw in few batches, draws through an orthographic camera, and renders offscreen for screenshots. It reads world state and nothing in the simulation depends on it.
- `crates/noir_cli`: the `noir` command-line tool, the window player, the control channel and the MCP server. It is also a library: a game crate hands it its systems with `GameDef`.
- `games/pong`: Pong, first to 5 against the computer. Play it with `cargo run --release -p pong -- run` (W/S or the arrow keys), or double-click the built `pong.exe`. Its `exam.replay` is a full match that a bot won over the control channel.
- `games/breakout`: Breakout, 60 bricks and 3 lives. A/D or the arrow keys. Its `exam.replay` is a bot clearing the wall without losing a life.
- `crates/noir_rules`: runs a game's `main.na` on the engine's world, and carries a running game over an edit.
- `crates/noir_player`: the player for browsers (WebGPU or WebGL2) and Android, with touch input.

- `examples/`: small scenes, one or more per feature, and the eleven sample games in Noira (see above).
- `scripts/gates.sh`: the checks every commit passes, in order: formatting, clippy, tests, the web build, the full exam and the seed-42 hash. Run it with `bash scripts/gates.sh`.

Third-party crates and their licenses are listed in `THIRD-PARTY-NOTICES.md`, and `noir licenses` prints the texts. `noir export` puts them beside the game as `engine-licenses.txt`. Keep that file when you give the game to others.
