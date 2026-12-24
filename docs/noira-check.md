# Test and export

Finding mistakes, proving that a game can be won, and giving it to others. Part of [Games in Noira](noira.md), which has the language and a whole game.

## Check without playing

```sh
noir check examples/flappy
```

This lists all mistakes in a game's rules and scene, each with its place, or says `ok`. It also finds names that nothing answers to, such as `pressed("jmp")` without a `bind jmp` in the scene, or a sound that isn't there. `noir run` plays such a game anyway and writes a `warning` for each. Without a folder, it checks the game in the current one. The exit code is 0 when everything is fine and 2 when not.

`noir check --speed` also says how each loop over things runs. A loop that takes eight things at a time is much faster with thousands of them. When one can't, it names the line in the way.

## Check by playing

A game can come with recordings that prove it can be won. Record one while you play, and say what has to be true at the end:

```sh
noir run --scene mygame --record mygame/tests/win.replay --goal "plate.finished" --goal "score.Counter.value >= 5"
```

After each change, `noir test` plays every recording in the game's folder and its `tests` folder, much faster than you could:

```
$ noir test mygame
mygame/tests/win.replay: failed. The goal `plate.finished` wasn't reached: it is `false`.
0 of 1 passed
```

- A goal is written like a condition in rules: `hero.x > 200`, `banner.text == "WON"` or `count(all Enemy) == 0`. `over()` is true when the game has ended. `plate.finished` alone means that it's true. When two components of the thing have such a field, name the one you mean, as in `score.Counter.value`.
- Each goal is a line in the recording, such as `goal plate.finished`, so you can also add or change it there.
- Only the goals count when a recording has some. A small change to the game often makes it play a bit differently from then on, and `noir test` just mentions that. Without a goal, everything has to be the same as when it was recorded.
- `noir run --headless --scene mygame --replay mygame/tests/win.replay` checks both, and adds the options for screenshots and `--dump` when you want to see why.
- `noir run --headless --scene mygame --debug --frames 60 --screenshot 60:shot.png` saves a picture with an outline around everything that can be touched, and its name. In a window, F3 shows the same and how long each part of a step takes. [The guide](guide.md#the-debug-view) says what the colors mean.
- You can write a recording by hand, too. `input 30 jump` presses `jump` in frame 30, and `input 40 jump:up` lets go.
- `click 5 play` presses the button of a menu that has the id `play`, wherever it is.
- `wait count(all Enemy) == 0` waits until something is true, and is written like a goal. The frames of the lines after it count from that moment. So the recording still fits when the game gets a bit slower or faster. `frames` is the most that the game may take:

```text
noir-replay 1
seed 1
frames 3000
click 5 play
wait count(all Enemy) == 0
click 30 next
wait banner.text == "LEVEL 2"
goal lives.Counter.value == 3
```

The exit code of `noir test` is 0 when all pass, 1 when one fails and 2 when there are none.

`examples/shards/tests/win.replay` picks up all five shards and ends on the plate. An export leaves recordings and the `tests` folder out.

## While you edit

Save any of the files and the running game picks it up. What play has changed stays, such as a score or a position. What is still at its starting value follows the file, so a new `speed=60` works at once.

If a file has a mistake, the game goes on with the version it had, and the log says where the mistake is and often how to fix it:

```text
main.na:15:21: `bird` has no field `impulze`. Did you mean `impulse`?
```

Some mistakes only show during play, such as an index past the end of a list. The rules undo what they did in that event, and the game stops with the message on screen until you save a fix. Without a window, `noir run` ends with exit code 2.

A run whose files changed can't be recorded, because no replay could play it again from the start.

## More than one file

`use hud` on a line of its own adds `hud.na` from the same folder. You can call its functions with or without the file's name in front: `hud.show(5)` and `show(5)` mean the same. `use patrol` also finds `libraries/patrol.na`, where Noi puts the libraries that a game uses. A library's functions have its name in front, as in `patrol.turn(guard)`.

`use noirengine` names the framework for games: `on tick`, `spawn`, `near` and everything else on this page that isn't part of Noira itself. Every game has it, so you can leave the line out for now. It doesn't look for a file, so don't call one of yours `noirengine.na`.

Only `main.na` can have `on start`, `on tick` and `on late`.

A library made for programs also works in a game if it only has functions that say their types. Some things are only for programs so far, such as `record`, `enum` and `const`. And `all`, `component`, `on`, `spawn` and `within` are words of games, so a game can't use a library that has a function or a variable with one of those names. The message says which one it is.

## Exporting

`noir export` makes a game that others can play, for desktop, web and Android:

```sh
noir export examples/flappy --out flappy-dist
```

For desktop, this takes less than a second and needs no Rust: the game is a copy of `noir` with your scene, your files and the finished rules in `main.rules` next to it. It only plays that game, and has none of the other commands. Keep them together. With a `noir` from a release, a web export needs no Rust either. It downloads the player for web pages once, about 15 MB, and puts the rules in `main.rules` and the game's other files in `main.files` beside the page. Android exports and games with Rust code need Rust and NoirEngine's source, and so does a web export with a `noir` that you built yourself.

Exported rules play exactly like in `noir run`, frame for frame. Both use the same machine code.

[A benchmark](../bench/noira/README.md) plays the same games in Noira and in Rust. Exported Noira rules are 1.7 to 3 times faster than ordinary Rust there, and slower than Rust tuned by hand. [Another one](../bench/languages/README.md) compares Noira with C, C++, Zig and more, without an engine.

Two things differ from `noir run`:

- After a mistake that only shows during play, what the rules changed earlier in that event stays changed.
- A game can also have Rust code in `src/main.rs`. Its scene and rules can't use components which that code adds. Declare them in `main.na` instead, and the Rust code can still read them.

## Noira's compiler

The first time you run a game in Noira, `noir` downloads Noira's compiler, about 2 MB. After that you don't need the internet. It keeps the compiler where [Noi](https://github.com/Noiraverse/Noi), Noira's package manager, keeps its own: in `%LOCALAPPDATA%\noi` on Windows. If you use both, each version is downloaded once. On other systems, which are paused, there is nothing to download: set the environment variable `NOIRA_COMPILER` to the path of a Noira that you built.

If the game's folder has a `noi.txt`, its line `noira VERSION` has to name the Noira that your NoirEngine uses. If it names another one, `noir` says which two they are and stops.

Noira is young and its syntax will change, so a game may need edits after an update. [`noir fix`](#games-from-before-00224) makes the ones that 0.0.224 needs.

## Games from before 0.0.224

NoirEngine 0.0.224 moved to a newer Noira, and games changed with it:

- The first line, `noira 1` or `noira 2`, is gone.
- In a function that works with `int`, `/` dropped the part after the dot. That is `//` now.
- `%` rounds down below zero, so `-7 % 3` is 2. It gave -1 before.
- Files with rules end in `.na`. `main.noi` and `main.noira` don't work any more.

`noir fix` changes the first two in the game's files, renames the files and lists each line it changed:

```sh
noir fix mygame
```

It can't know what you want below zero, so it lists the lines with a `%` or `//` whose left side could get there. Look at those yourself. If the rules have a mistake, it says so and changes nothing. It also changes libraries that only work in games, because they have a `component` or a function that doesn't say its types. Other libraries stay as they are: get a newer version of each, or run `noira fix` on its file.

## What doesn't work yet

- `noir` plays games only. A Noira file with `fn main()` is a program, which `noira build` makes.

- A level in a folder can't use images, models or tilemaps from outside of that folder. It can use a prefab beside `main.scene`, so put the thing with the image or model into one.

## The sample games

All eleven sample games are in `examples/`, from `examples/pong` to the 3D shooter `examples/arena`. The Rust version of each is in `games/`. Ten of them match the recording of the Rust version, hash for hash. Ring (`arena`) has its own recording, because `hypot` in Noira can differ from the engine's in the last digit.
