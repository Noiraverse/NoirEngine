# NoirEngine API guide for agents

Start with [Games in Noira](noira.md). This page has the commands, the format of scenes and every field of the basic components.

## Running

| Command | What it does |
|---|---|
| `noir new NAME` | Makes a game in the folder `NAME`: `main.scene` and `main.na`. It never overwrites anything. |
| `noir run --scene PATH` | Plays a game in a window. `PATH` can be a file or a folder with `main.scene`. When you save its rules, the game goes on with the new ones. After a change in a scene or a component it starts again. |
| `noir run --scene PATH --headless --frames N` | Runs N steps of 1/60 second with no window and prints the hash of the state. `--dump` prints the whole state. |
| `noir run ... --screenshot FRAME:out.png` | Saves a picture after FRAME frames. With `--headless` the window stays hidden. |
| `noir run ... --record r.txt` / `--replay r.txt` | Saves the inputs or plays them back, and checks the hashes. |
| `noir check [GAME] [--speed]` | Lists mistakes in a game's rules and scene. `--speed` also says how each loop runs. |
| `noir test [GAME]` | Plays its replays and says which reach their [goals](noira-check.md#check-by-playing). |
| `noir export GAME [--out DIR]` | Builds the game for its players into `DIR` (default `GAME/dist`), with every file it needs: images, sounds, fonts, models and maps. It leaves out rules, scenes, `src`, `target`, `build`, `tests`, `scripts`, `tools`, files that begin with a dot, replays, `.md` files and scripts. |
| `noir fix [GAME]` | Updates Noira files from before 0.0.224 ([more](noira-check.md#games-from-before-00224)). |
| `noir projects` | A window for people to make, import, run and remove their games ([more](../manager/README.md)). Only for Windows so far. |
| `noir licenses` | Prints the licenses of what `noir` and exported games contain. |

Every run writes `noir-result.json`. Exit codes are 0 for pass, 1 when a replay plays differently or misses a goal, 2 for a mistake in the words or the game (the reason names the line and the fix) and 3 when no window can be opened.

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
- `include enemy.scene`, as an entity's first line, copies the first entity of that file (a prefab). Component lines after it override only the fields they name: `Sprite color=#00ff00` keeps the prefab's size. Prefabs can include prefabs. Paths are relative to the scene.

## Built-in components

| Component | Fields | Default |
|---|---|---|
| `Position` | `x`, `y`: center, in world units | 0 |
| `Velocity` | `x`, `y`: units per second | 0 |
| `Sprite` | `w`, `h`: size; `color`: `#rrggbb` or `#rrggbbaa` (sRGB) | `w` and `h` are required; `color` is white |
| `Angle` | `deg`: turns the sprite about its center, +x toward +y (clockwise on screen) | 0 |
| `Layer` | `order`: higher draws on top; `ysort`: within an order, a lower bottom edge draws on top | 0, false; no `Layer` draws at order 0 in entity order |
| `Text` | `text`: in quotes when it has spaces, e.g. `text="SCORE 0"`; `size`: world units per font pixel; `color`; `font`: a `.ttf` or `.otf` file | `text` is required; `size` 1; white; the pixel font |

Text uses the built-in 5x7 pixel font, centered on the entity's `Position`. Each character is 6 font pixels wide with the gap. It has digits, signs and upper case letters, also with Vietnamese and European accents. What it lacks is a hollow box. With `font=fonts/title.ttf`, text uses that font instead, with an em of 8 x `size` units, and any character it lacks falls back to the pixel font. Text draws over sprites. In a quoted value, write `\"` for a quote and `\\` for a backslash.

Each entity also gets a `Name` with its id.

`Image` draws a `Sprite` with a PNG instead of a flat color: `Image file=images/ship.png`. The sprite's `w` and `h` set the size and its `color` tints the image (white keeps it as is). Pixels stay sharp (nearest filtering). A scene's images share one texture atlas, so sprites with different images still draw in one batch. For a sprite sheet of equal cells, add `cols` and `rows`; `cell` picks one, counting left to right, then top to bottom, from 0. Paths are relative to the scene file. A missing or broken file is an error when the scene loads. Put images in `images/`, because `noir export` copies that folder.

`Animation` steps an `Image` through sheet cells: `Animation first=4 count=4 every=6` shows cells 4, 5, 6 and 7 for 6 frames each, then starts over. With `looping=false` it stops on the last cell. A game restarts one by setting its `tick` to 0, or plays another by changing `first` and `count`.

## 3D

3D scenes (`Camera3d`, `Transform`, `Mesh`, `Sun`) are described in [api-3d.md](api-3d.md).

## Camera, lights, particles and tilemaps

A follow camera (`Camera2d`), 2D lights (`Light2d`), particle emitters (`Emitter`) and tilemaps (`Tilemap`) are described in [api-2d.md](api-2d.md).

## Physics components

| Component | Fields | Default |
|---|---|---|
| `Body` | `kind`: `dynamic` (falls, gets pushed), `fixed` (walls, floors) or `kinematic` (moved only by its `Velocity` or your rules, pushes others); `fixed_rotation`: `true` or `false` | `dynamic`, `false` |
| `Collider` | `shape`: `box` (needs `w`, `h`) or `ball` (needs `r`); `restitution` (bounce, 0 to 1), `friction`, `density`, `sensor` (reports contacts but doesn't push) | `box`, 0, 0.5, 1, `false` |
| `Joint` | ties this body to the body with scene id `to`. `kind`: `revolute` (hinge), `prismatic` (slides along `ax`, `ay`) or `fixed` (weld); `x`, `y`: the pivot on this body, from its center; `tx`, `ty`: the pivot on `to` (by default, wherever that point starts); `min` < `max` limits the angle in degrees or the slide in units. Jointed bodies don't collide | `revolute`; `to` is required |
| `HitSound` | `sound` (a sound name), `volume` (0 to 1). Plays when the entity starts touching something solid, panned by where it is on the screen | volume 1 |

An entity needs `Position`, `Body` and `Collider` to take part, and leaves the simulation when it loses one. Sizes and `density` must be above 0, and `restitution` and `friction` can't be negative. An `Angle` turns the collider and the sprite, so a fixed box with `Angle deg=30` is a ramp. Each frame a scene runs these systems in order:

1. `input` and `steer` read the keys and set `Move` velocities.
2. `on tick` of the game's rules.
3. `seek` steers every [`Seek`](api-2d.md#finding-a-way), then `clamp` applies `Clamp` limits.
4. `motion` moves entities that have a `Velocity` and no `Body`.
5. `physics` steps the physics world and writes `Position`, `Velocity` and `Angle` (radians) back to dynamic bodies.
6. [`touches`](api-2d.md#what-touches-what) fills in each `Touches`, then `hit_sounds` plays each new solid contact's `HitSound`.
7. `bounce` runs the arcade pieces below, then `attach` puts every [`Parent`](api-2d.md#attaching-entities)'s child in its place.
8. `on late` of the game's rules, then `attach` again.

Setting a body's `Position`, `Angle` or `Velocity` in rules teleports, turns or kicks it. [`Group` and `OneWay`](noira-touch.md#what-passes-through-what) say what passes through it. Edits to its `Body` or `Collider` take effect on the next step, and removing its `Joint` lets it go. Gravity is 600 units/s² downward. A `gravity X Y` line at the top of the scene changes it. The solver takes four small steps in each frame, and its bodies have the same numbers on every computer. [`Touches`](api-2d.md#what-touches-what) says what a thing touches, and a sensor notices kinematic bodies too.

## Arcade pieces

These components make ball-and-paddle games with few or no rules:

| Component | Fields | What it does |
|---|---|---|
| `Bouncer` | `speed` 120, `grow` 1, `max` 400, `home_x`, `home_y`, `steep` 0 | A ball that always moves at exactly `speed`, at least `steep` degrees up or down so it can't get stuck between two side walls. Give it a dynamic `Body` with `fixed_rotation=true` and a ball `Collider` with `restitution=1 friction=0`. |
| `Paddle` | `angle` 55 | Sends a `Bouncer` back off at up to `angle` degrees, more the further from the middle it hits, and multiplies its speed by `grow` up to `max`. A wide paddle sends it up or down, a tall one left or right. |
| `Scorer` | `counter` (an entity id), `add` 1, `despawn` false, `reset` false, `serve_x` 1, `serve_y` 0 | When a `Bouncer` touches it: adds `add` to that `Counter`, removes itself if `despawn` (a brick), and if `reset` (a goal) puts the ball home heading (`serve_x`, `serve_y`). |
| `Counter` | `value` 0, `label`, `end_at` (-1: never), `end_text` | Shows `label` and `value` in its entity's `Text`. When `value` reaches `end_at` (a change that would step past it stops there), the text becomes `end_text` and every `Bouncer` stops: game over. |
| `Again` | `action` fire, `text`, `wait` 45, `ticks` | Shows `text` in its entity's `Text` once a game has been over for `wait` frames, then waits for `action` (or any of several, with spaces between). Rules ask `play_again()` while the game is over and reset when it's true. |
| `Clamp` | `min_x`, `max_x`, `min_y`, `max_y` | Keeps a moving entity's center inside the limits. |

Pong uses all six. Rules change a `Counter` with `add(score, 10)` and `set(lives, 3)`, and end the game with `stop(banner, "GAME OVER")`.

## Input

A scene binds keys to actions with `bind jump Space W`, rules read them with `held` and `pressed`, and players can change them. See [api-input.md](api-input.md).

## Sound

Built-in sounds need no files: `blip`, `hit`, `coin`, `jump`, `explosion` and `tone`. Put WAV or Ogg Vorbis files in a `sounds/` folder next to the scene to add your own; `sounds/laser.wav` or `sounds/laser.ogg` is the sound `laser`. Ogg keeps music small. A broken file stops the run with an error naming it.

[`Music` and `Volumes`](noira-levels.md) play looping tracks and set the volume. Rules play an effect with `play("coin", 0.4)`. A run without a window is silent.
