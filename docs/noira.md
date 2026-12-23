# Games in Noira

[Noira](https://github.com/Noiraverse/Noira) is a small language for game rules. Put a `main.na` next to a game's `main.scene`, and `noir run` plays by it. There is no Rust code to write and nothing to compile:

```sh
noir run --scene examples/flappy
```

All eleven sample games are in `examples/`, from `examples/pong` to the 3D shooter `examples/arena`. The Rust version of each is in `games/`. Ten of them match the recording of the Rust version, hash for hash. Ring (`arena`) has its own recording, because `hypot` in Noira can differ from the engine's in the last digit.

`noir new mygame --noira` makes a folder with both files to start from, and `noir run --scene mygame` plays it.

The file can also be called `main.noi` or `main.noira`. If a folder has more than one, the game plays by `main.na` first, then `main.noi`, then `main.noira`, and `noir` warns you about the one it ignores.

The first time you run a game in Noira, `noir` downloads Noira's compiler, about 2.4 MB. After that you don't need the internet. It keeps the compiler where [Noi](https://github.com/Noiraverse/Noi), Noira's package manager, keeps its own: in `%LOCALAPPDATA%\noi` on Windows. If you use both, each version is downloaded once. On other systems, which are paused, there is nothing to download: set the environment variable `NOIRA_COMPILER` to the path of a Noira that you built.

If the game's folder has a `noi.txt`, its line `noira VERSION` has to name the Noira that your NoirEngine uses. If it names another one, `noir` says which two they are and stops.

Noira is young and its syntax will change, so a game may need edits after an update. Its [README](https://github.com/Noiraverse/Noira#the-language-so-far) lists the whole language.

## What it looks like

The scene says what is there:

```text
noir-scene 1
[player]
Position x=160 y=90
Velocity
Sprite w=8 h=8 color=#7fd1ae
Move
[enemy]
Position x=20 y=20
Velocity
Sprite w=8 h=8 color=#ff6060
```

`main.na` says what happens:

```
noira 2

on tick
  let dx = player.x - enemy.x
  let dy = player.y - enemy.y
  let far = hypot(dx, dy)
  if far > 4
    enemy.vx = dx / far * 30
    enemy.vy = dy / far * 30
```

- `on start` runs once, `on tick` every frame before motion and physics, and `on late` after physics.
- Rules can read and change any engine component. Fields have the names they have in a scene file, such as `crate.Body.kind = "fixed"`. `x y`, `vx vy` and `w h` belong to `Position`, `Velocity` and `Sprite`. For those fields of other components, write the component too, as in `crate.Transform.x`.
- `component Enemy hp=3` declares a component of the game's own. The scene can then use it, and saves, replays and `query` include it.
- To play without gravity, put `gravity 0 0` above the first `[id]` in the scene.
- `play("coin", 0.4)` plays a sound at that volume.

## Check without playing

```sh
noir check examples/flappy
```

This lists the mistakes in a game's rules and scene, each with its file, line and column, or says `ok`. Without a folder, it checks the game in the current one. The exit code is 0 when everything is fine and 2 when not.

`noir check --speed` also says how each loop over things runs. A loop that takes eight things at a time is much faster with thousands of them. When one can't, it names the line in the way.

## More than one file

`use hud` on a line of its own adds `hud.na` from the same folder. `use patrol` also finds `libraries/patrol.na`, where Noi puts the libraries that a game uses. A library's functions have its name in front, as in `patrol.turn(guard)`.

`use noirengine` names the framework for games: `on tick`, `spawn`, `near` and everything else on this page that isn't part of Noira itself. Every game has it, so you can leave the line out for now. It doesn't look for a file, so don't call one of yours `noirengine.na`.

Only `main.na` can have `on start`, `on tick` and `on late`. The first line can be `noira 1` or `noira 2`, and both are the same for a game. Begin a library with `noira 2`, because then programs can use it too.

## While you edit

Save any of the files and the running game picks it up. What play has changed stays, such as a score or a position. What is still at its starting value follows the file, so a new `speed=60` works at once.

If a file has a mistake, the game goes on with the version it had, and the log says where the mistake is and often how to fix it:

```text
main.na:15:21: `bird` has no field `impulze`. Did you mean `impulse`?
```

Some mistakes only show during play, such as an index past the end of a list. The rules undo what they did in that event, and the game stops with the message on screen until you save a fix. Without a window, `noir run` ends with exit code 2.

A run whose files changed can't be recorded, because no replay could play it again from the start.

## Exporting

`noir export` makes a game that others can play, for desktop, web and Android:

```sh
noir export examples/flappy --out flappy-dist
```

For desktop, this takes less than a second and needs no Rust: the game is a copy of `noir` with your scene, your files and the finished rules in `main.rules` next to it. Keep them together. With a `noir` from a release, a web export needs no Rust either. It downloads the player for web pages once, about 15 MB, and puts the rules in `main.rules` and the game's other files in `main.files` beside the page. Android exports and games with Rust code need Rust and NoirEngine's source, and so does a web export with a `noir` that you built yourself.

Exported rules play exactly like in `noir run`, frame for frame. Both use the same machine code.

[A benchmark](../bench/noira/README.md) plays the same games in Noira and in Rust. Exported Noira rules are 1.7 to 3 times faster than ordinary Rust there, and slower than Rust tuned by hand.

Two things differ from `noir run`:

- After a mistake that only shows during play, what the rules changed earlier in that event stays changed.
- A game can also have Rust code in `src/main.rs`. Its scene and rules can't use components which that code adds. Declare them in `main.na` instead, and the Rust code can still read them.

## What doesn't work yet

- `noir` plays games only. A Noira file with `fn main()` is a program, which `noira build` makes.

- Rules can't switch levels, spawn prefabs, read contacts, or use the mouse and sticks.
