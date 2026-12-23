# NoirEngine API guide for agents

This is the short version. Everything here is checked by tests in the repository.

## Running

| Command | What it does |
|---|---|
| `noir new NAME` | Creates a game crate in folder `NAME`: `main.scene`, `src/main.rs` and `Cargo.toml`. It never overwrites anything. |
| `noir export GAME [--web \| --android] [--out DIR]` | Release-builds the game into `DIR` (default `GAME/dist`): its executable and every file and folder beside `main.scene` (scenes, images, sounds, fonts, models, levels). It leaves out the build (`src`, `target`, `build`, `Cargo.*`), `tests/`, `scripts/`, `tools/`, `golden/`, dotfiles, and anywhere in the tree replays, exam goals, `.rs`, `.md` and script files. A game whose rules are all in Noira is copied and not built, so it needs no Rust, and with a `noir` from a release that goes for `--web` too. Otherwise `--web` and `--android` build the game's code into the browser player or an APK. |
| `noir run --scene PATH` | Plays a scene in a window. `PATH` can be a file or a folder with `main.scene`. Saving the file reloads it. Saving an image or a sound in `sounds/` swaps it in while the game keeps running. For a game crate it plays the scene without the game's Rust code, and says so; play the whole game with `cargo run --release -- run` in its folder. |
| `noir run --scene PATH --headless --frames N` | Runs N fixed 60 Hz steps with no window and prints the state hash. |
| `noir run ... --screenshot FRAME:out.png` | Headless only. Saves a 640x360 PNG of the state after FRAME frames. |
| `noir run ... --control 127.0.0.1:0` | Accepts JSON commands over TCP, one per line. See [the guide](guide.md#driving-a-game-from-an-agent). |
| `noir run ... --record r.txt` / `--replay r.txt` | Saves the inputs or plays them back, and checks state hashes. |
| `noir check [GAME] [--speed]` | Lists the mistakes in a game's rules and scene without playing it. `--speed` also says how each loop runs. |
| `noir fix [GAME]` | Brings the Noira files of a game from before 0.0.224 up to date and lists what it changed ([more](noira.md#games-from-before-00224)). |
| `noir projects` | Opens a window for people, with their games in a list, to make, import, run and remove them ([more](../manager/README.md)). Only tested on Windows. On Linux it needs SDL 3.4 or later from the system. |
| `noir mcp` | Offers all of the above as MCP tools. `noir_launch` takes `scene`. |
| `noir exam` | Prints the scorecard. |

Every run writes `noir-result.json`. Exit codes are 0 for pass, 1 when a replay diverges, 2 for bad input (the reason names the line and the fix) and 3 when no window or GPU is available.

## Scene files

```text
noir-scene 1
# the visible area in world units (default 320 180), then the background color
view 320 180
clear #101018

# an entity id: a-z, 0-9 and _, unique in the file
[paddle_left]
Position x=12 y=90
Sprite w=4 h=28 color=#ffffff
```

- Settings (`view`, `clear`, `gravity`, `window`, `bind`) come before the first `[id]`. `gravity 0 0` turns off gravity for 2D bodies. `window title="Block Hop" w=1280 h=720 fullscreen=false vsync=true` sets the desktop window: its title, its size in pixels before display scaling (64 to 16384), borderless fullscreen, and whether frames wait for the display. Each field is optional; the defaults are "NoirEngine", 960 by 540, windowed, with vsync.
- Each line under an id is one component: its name, then `key=value` fields. Fields you leave out take their default. Unknown components or fields are errors.
- Entities spawn in file order, so the same file always gives the same state hash.
- World y grows downward, and (0,0) is the top-left of the view.
- Lines starting with `#` are comments. A `#` later in a line is part of the value, as in `color=#ffffff`, so a comment can't follow a setting or component on its line.
- Every file a scene names (images, models, fonts, tilemaps, includes, and the files inside a `.gltf`) must be inside the scene's folder: a relative path with no `..`, drive or leading `/`. Anything else is an error when the scene loads, so a downloaded scene can't read other files on the disk.
- `include enemy.scene`, as an entity's first line, copies the first entity of that file (a prefab). Component lines after it override only the fields they name: `Sprite color=#00ff00` keeps the prefab's size. Prefabs can include prefabs. Paths are relative to the scene, `noir export` copies every top-level `.scene` file, and saving a prefab reloads the scenes that include it.

## Built-in components

| Component | Fields | Default |
|---|---|---|
| `Position` | `x`, `y`: center, in world units | 0 |
| `Velocity` | `x`, `y`: units per second | 0 |
| `Sprite` | `w`, `h`: size; `color`: `#rrggbb` or `#rrggbbaa` (sRGB) | `w` and `h` are required; `color` is white |
| `Angle` | `deg`: turns the sprite about its center, +x toward +y (clockwise on screen) | 0 |
| `Layer` | `order`: higher draws on top; `ysort`: within an order, a lower bottom edge draws on top | 0, false; no `Layer` draws at order 0 in entity order |
| `Text` | `text`: in quotes when it has spaces, e.g. `text="SCORE 0"`; `size`: world units per font pixel; `color`; `font`: a `.ttf` or `.otf` file | `text` is required; `size` 1; white; the pixel font |

Text uses the built-in 5x7 pixel font and is centered on the entity's `Position`. Each character is 6 font pixels wide, including the gap. It covers digits, A to Z (lower case draws as upper case) and common punctuation. A character the font lacks draws as a hollow box. With `font=fonts/title.ttf`, text uses that font instead, with an em of 8 x `size` units, and any character it lacks falls back to the pixel font. Text draws over sprites. In a quoted value, write `\"` for a quote and `\\` for a backslash.

Each entity also gets a `Name` with its id.

`Image` draws a `Sprite` with a PNG instead of a flat color: `Image file=images/ship.png`. The sprite's `w` and `h` set the size and its `color` tints the image (white keeps it as is). Pixels stay sharp (nearest filtering). A scene's images share one texture atlas, so sprites with different images still draw in one batch. For a sprite sheet of equal cells, add `cols` and `rows`; `cell` picks one, counting left to right, then top to bottom, from 0. Paths are relative to the scene file. A missing or broken file is an error when the scene loads, and so is an image over 4096 pixels on a side, the largest every browser GPU can hold. Put images in `images/`, because `noir export` copies that folder.

`Animation` steps an `Image` through sheet cells: `Animation first=4 count=4 every=6` shows cells 4, 5, 6 and 7 for 6 frames each, then starts over. With `looping=false` it stops on the last cell. A game restarts one by setting its `tick` to 0, or plays another by changing `first` and `count`.

## 3D

3D scenes (`Camera3d`, `Transform`, `Mesh`, `Sun`) are described in [api-3d.md](api-3d.md).

## Camera, lights, particles and tilemaps

A follow camera (`Camera2d`), 2D lights (`Light2d`), particle emitters (`Emitter`) and tilemaps (`Tilemap`) are described in [api-2d.md](api-2d.md).

## Physics components

| Component | Fields | Default |
|---|---|---|
| `Body` | `kind`: `dynamic` (falls, gets pushed), `fixed` (walls, floors) or `kinematic` (moved only by your code, pushes others); `fixed_rotation`: `true` or `false` | `dynamic`, `false` |
| `Collider` | `shape`: `box` (needs `w`, `h`) or `ball` (needs `r`); `restitution` (bounce, 0 to 1), `friction`, `density`, `sensor` (reports contacts but doesn't push) | `box`, 0, 0.5, 1, `false` |
| `Joint` | ties this body to the body with scene id `to`. `kind`: `revolute` (hinge), `prismatic` (slides along `ax`, `ay`) or `fixed` (weld); `x`, `y`: the pivot on this body, from its center; `tx`, `ty`: the pivot on `to` (by default, wherever that point starts); `min` < `max` limits the angle in degrees or the slide in units. Jointed bodies don't collide | `revolute`; `to` is required |
| `HitSound` | `sound` (a sound name), `volume` (0 to 1). Plays when the entity starts touching something solid, panned by where it is on the screen | volume 1 |

An entity needs `Position`, `Body` and `Collider` to take part, and leaves the simulation when it loses one. Sizes and `density` must be above 0, and `restitution` and `friction` can't be negative. An `Angle` turns the collider along with the sprite, so a fixed box with `Angle deg=30` is a ramp. Each frame a scene runs these systems in order:

1. `input` and `steer` read the keys and set `Move` velocities.
2. The game's own systems.
3. `seek` steers every [`Seek`](api-2d.md#finding-a-way), then `clamp` applies `Clamp` limits.
4. `motion` moves entities that have a `Velocity` and no `Body`.
5. `physics` steps the physics world and writes `Position`, `Velocity` and `Angle` (radians) back to dynamic bodies.
6. `hit_sounds` plays each new solid contact's `HitSound`.
7. `bounce` runs the arcade pieces below, then `attach` puts every [`Parent`](api-2d.md#attaching-entities)'s child in its place.
8. The game's late systems, then `attach` again.

Setting a body's `Position`, `Angle` or `Velocity` in your own system teleports, turns or kicks it. Edits to its `Body` or `Collider` take effect on the next step, and removing its `Joint` lets it go. Gravity is 600 units/s² downward. A `gravity X Y` line at the top of the scene changes it, and a `noir_physics::Gravity([x, y])` resource in Rust wins over that line. The `noir_physics::Contacts` resource lists this frame's contacts as they start and stop, including those that stop because an entity was despawned. A sensor reports kinematic bodies too. `contacts.started_with(e)` gives the entities that just touched `e`. `noir_physics::query::raycast(world, from, dir, max)` and `boxcast(world, from, w, h, dir, max)` return the nearest non-sensor collider as a `Hit` (`entity`, `point`, `normal`, `distance`), as of the last physics step.

Sprites turn with their entity's `Angle`, so a spinning body's sprite spins with it.

## Arcade pieces

Ball-and-paddle games can be built from these components with little or no code (`noir_physics::arcade`):

| Component | Fields | What it does |
|---|---|---|
| `Bouncer` | `speed` 120, `grow` 1, `max` 400, `home_x`, `home_y`, `steep` 0 | A ball that always moves at exactly `speed`, at least `steep` degrees up or down so it can't get stuck between two side walls. Give it a dynamic `Body` with `fixed_rotation=true` and a ball `Collider` with `restitution=1 friction=0`. |
| `Paddle` | `angle` 55 | Sends a `Bouncer` back off at up to `angle` degrees, more the further from the middle it hits, and multiplies its speed by `grow` up to `max`. A wide paddle sends it up or down, a tall one left or right. |
| `Scorer` | `counter` (an entity id), `add` 1, `despawn` false, `reset` false, `serve_x` 1, `serve_y` 0 | When a `Bouncer` touches it: adds `add` to that `Counter`, removes itself if `despawn` (a brick), and if `reset` (a goal) puts the ball home heading (`serve_x`, `serve_y`). |
| `Counter` | `value` 0, `label`, `end_at` (-1: never), `end_text` | Shows `label` and `value` in its entity's `Text`. When `value` reaches `end_at` (a change that would step past it stops there), the text becomes `end_text` and every `Bouncer` stops: game over. |
| `Again` | `action` fire, `text`, `wait` 45, `ticks` | Shows `text` in its entity's `Text` once a game has been over for `wait` frames, then waits for `action` (or any of several, with spaces between). Your code asks `arcade::play_again(world)` while the game is over and resets when it returns true. |
| `Clamp` | `min_x`, `max_x`, `min_y`, `max_y` | Keeps a moving entity's center inside the limits. |

Pong uses all six: its own code is 61 lines, for no gravity, the computer paddle and a new match.

Games that keep score in their own code call `arcade::count(world, "score", 10.0)` to add to a `Counter` (it returns the new value) and `arcade::set_count(world, "lives", 3.0)` to set one. Both update its text. `arcade::stop(world, "banner", "GAME OVER")` stops everything that moves and shows the text. `arcade::serve(world, 120.0, 1.0, 0.3)` starts every ball from home, and `arcade::clear::<Rock>(world)` removes every entity with a `Rock`.

## Input

A scene binds keys to actions with `bind jump Space W`, systems read them from the `Input` resource, and players can rebind them. See [api-input.md](api-input.md).

## Sound

Built-in sounds need no files: `blip`, `hit`, `coin`, `jump`, `explosion` and `tone`. Put WAV or Ogg Vorbis files in a `sounds/` folder next to the scene to add your own; `sounds/laser.wav` or `sounds/laser.ogg` is the sound `laser`. Ogg keeps music small. A broken file stops the run with an error that names it. An unknown sound name logs a `sound_error` event once, with the known names.

From Rust, `noir_core::audio::play(world, "coin", volume, pan)` plays an effect and `play_music(world, "theme", volume)` starts a looping track in place of the last one. Both only log the request. In a window the mixer plays it; headless runs don't make sound, but the result file lists every sound under `sounds` with its frame, volume, pan and bus, the same on every run. Tests check sound by comparing that list.

## Game crates

A game is a small Rust crate, or a folder with rules in [Noira](noira.md), which `noir new pong --noira` writes. `noir new pong` writes the crate:

```rust
fn main() -> std::process::ExitCode {
    noir_cli::GameDef::new()
        .scene(concat!(env!("CARGO_MANIFEST_DIR"), "/main.scene"))
        .component::<Score>()          // usable in main.scene
        .system("serve", serve)        // after input, before movement and physics
        .late_system("goals", goals)   // after physics: sees this frame's contacts
        .run()
}

fn serve(world: &mut World) {}
fn goals(world: &mut World) {}
```

Start game files with `use noir_core::prelude::*;`. It brings in `World`, `Entity`, the built-in components, `Input`, `Move`, `find`, `set_text` (sets the text of the entity with a scene id), `play` and `scene_component!`.

`scene_component!` declares a component that scene files can use, with a default for each field. Fields can be `f32`, `u32`, `bool` or `String`:

```rust
scene_component! {
    #[derive(Copy)]
    struct Score { left: u32 = 0, right: u32 = 0 }
}
```

A scene then writes `Score` or `Score left=2`, saving writes every field back, and an unknown field or a bad value is an error with its line number. Register it with `.component::<Score>()`.

The game's binary is the whole `noir` tool with the game built in. `cargo run --release -- run` plays it in a window; `-- run --headless --replay r.replay`, `-- exam` and `-- mcp` work the same as with `noir`. Without `--scene` it plays `main.scene` from the executable's folder if there is one, otherwise the scene given to `GameDef::scene`. Started with no arguments, as with a double-click, it plays in a window, and on Windows it closes the console window it was given. To hand a game to someone, `noir export GAME` puts the executable, its scenes and its assets in one folder. `noir run --scene pong` still plays the scene alone, without the game's systems.

A game inside the engine's `games/` folder joins the engine workspace and shares its build cache, so the first build takes seconds. A game anywhere else is its own workspace and points at the engine checkout that made it; its first build compiles the engine too.

For `noir exam`, a game in `games/NAME` adds two files. `exam.replay` is a recording that plays the game to its goal, with checkpoints. `exam.goal` lists lines that must appear in the final `--dump`, such as `Score side=left value=3`. The exam builds the game, plays the replay headless, and passes when the checkpoints match and every goal line is there.

## World

A system is a `fn(&mut World)`. `world.spawn()`, `insert(e, c)`, `get::<T>(e)`, `get_mut`, `remove`, `despawn(e)`, `entities_with::<T>()` (sorted), `query::<T>()`, `join_mut::<A, B>(|e, a, b| ...)` (fast), `defer(|w| ...)`, resources and `world.rng`, the seeded random generator every game must use, are in [api-world.md](api-world.md), with loading and saving scenes from Rust. So are `change_scene`, which switches levels and leaves entities that have a `Keep` component, and `spawn_prefab`, which adds a scene file's entities to the running game.
