# Using NoirEngine

How to run, test and export games, and how the engine is built. The [README](../README.md) has the overview, [Games in Noira](noira.md) the language and a whole small game, and [api.md](api.md) is the reference for scenes.

## Start

Download `noir.exe`, or `noir-linux` for Linux, from the [latest release](https://github.com/Noiraverse/NoirEngine/releases/latest). It is one file and needs nothing beside it. On Linux, call it `noir` and mark it as a program with `chmod +x noir`.

```sh
noir new mygame              # a folder with main.scene and main.na
noir run --scene mygame      # plays it in a window
noir export mygame           # mygame/dist, ready to zip
```

On Linux a game only plays without a window so far, with `--headless`.

`noir` never asks questions, so scripts and AI agents can use it. It logs JSON lines to stderr, or to `--log FILE`, and writes `noir-result.json`, or `--result FILE`, with the status, the exit code, the reason, the seed, the number of frames, the last hash and a hash of the state every 60 frames. The exit code is 0 when all went well, 1 when a replay plays differently or a goal isn't reached, 2 for wrong words or a mistake in the game, and 3 when no window can be opened.

## Scenes and game folders

A game is a folder with a `main.scene`, and with a `main.na` when it has rules:

```text
noir-scene 1
view 320 180
clear #101018

[ball]
Position x=160 y=90
Velocity x=70 y=45
Sprite w=6 h=6 color=#f2d16b
```

`noir run --scene mygame` builds the rules of the game and starts them in a window. The first time, it also builds the program with the window, which takes a few seconds and then works for every game. A game that didn't change starts at once, because `noir` keeps the last 60 programs, in `%LOCALAPPDATA%\noir` on Windows and in `~/.cache/noir` on Linux. The environment variable `NOIR_KEEP` names another folder.

While a game is open, saving one of its files builds it again and starts it from the beginning. When there is a mistake in it, the log says where, and the old game stays open.

`examples/` has 41 small scenes and games, and together they use every component. The first lines of each say what it shows and which keys it has.

## Screenshots

```sh
noir run --headless --scene mygame --frames 600 --screenshot 0:start.png --screenshot 600:end.png
```

`FRAME:PATH` saves what the window would show after that many frames, and frame 0 is the start. The window stays hidden. This needs Windows. Another graphics card can draw a pixel slightly differently, so compare pictures from one computer only. The hashes of the state are the same on all of them.

## Inputs and replays

Inputs are plain text, one line for each action:

```text
noir-replay 1
seed 42
frames 600
input 100 jump
input 130 jump:up
```

```sh
noir run --headless --scene mygame --replay script.txt --record run.txt
```

`run.txt` gets the same inputs and a `checkpoint FRAME HASH` line every 60 frames, or as often as `--checkpoint-every N` says. When it is played again, every checkpoint has to match, and the first one that doesn't ends the run and is named.

[Test and export](noira-check.md#check-by-playing) has goals, `click` and `wait`, and `noir test`, which plays all recordings of a game.

## Build it from source

You need the version of [Noira](https://github.com/Noiraverse/Noira) that `noira.txt` names, with its commit and the SHA-256 of its files. On Windows, `bootstrap.bat` in Noira's repository builds it in a few seconds. With the path of the compiler in the environment variable `NOIRA`:

```sh
git clone https://github.com/Noiraverse/NoirEngine
cd NoirEngine
noira run engine/build.na            # build/noir.exe
noira run tests/run.na               # all tests, in about a minute
```

`engine/build.na` can also build for the other system: `--for windows --compiler path/to/noira.exe`, because `noir` carries the compiler of the system that it runs on.

## Layout

- `engine`: the engine and the tool. `noir*.na` are the tool. `game_scene.na`, `game_check.na` and `game_write.na` read a game, check it and write the program that plays it. The rest goes into that program: physics in 2D (`game_physics.na`) and 3D (`game_solids.na`, `game_joints.na`, `game_walker.na`), finding a way (`game_ground.na`), what a window draws (`game_window.na`, `game_letters.na`, `game_lights.na`, `game_space.na`, `game_figures.na`) and more. `game_host.na` is the window that `noir run` starts. It loads the rules of a game from a DLL and can take newer ones while it runs. An exported game has everything in one program. The first lines of each file say what it does.
- `libraries/noice`: a copy of [Noice](https://github.com/Noiraverse/Noice), which opens the window through Win32, draws through Vulkan or with the processor, and plays sound. Change it there first.
- `manager`: the [project manager](../manager/README.md) that `noir projects` opens.
- `examples`: small scenes and games, with recordings of games that are won.
- `tests`: [how the engine is tested](testing.md).
- `bench`: [the engine against itself](../bench/engine/README.md), [rules in Noira and other languages](../bench/languages/README.md), and [Godot's own benchmarks](../bench/godot/README.md).
