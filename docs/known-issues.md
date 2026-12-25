# Known issues

NoirEngine is early and has open bugs. This page lists the main ones, mostly from reviews of v0.0.94 and v0.0.267. Each fix removes its line here and gets an entry in the [changelog](../CHANGELOG.md).

Only open scenes, models and save files that you trust. The engine doesn't check every value in them yet, and a bad one can crash or hang it.

## Files and saves

- A scene or recording that starts with a byte order mark is refused. PowerShell 5 writes one with `-Encoding UTF8`. Save the file as UTF-8 without it.
- A desktop export copies files of kinds it doesn't know, such as `password.key`, without a word. Look through the folder before you share it.
- An export leaves out folders of the game whose names begin with `dist`, such as `distance`, without a word. It can also be told to write into one of them. Give such a folder another name.
- `bindings.txt` keeps the keys of every action, so a new version of a game can't add a key to an action for players who changed one.
- `noir new con` makes a folder with a name that Windows reserves. It has only been tried on Linux.
- A folder of sounds that can't be read counts as one without sounds.
- Nobody has heard sound from an Android export yet. In the emulator it starts, stops in the background and restarts without errors, but that machine had no audio.

## 3D drawing

- The first frame with post effects can stutter when no scene, rule or Rust file in the game's folder says `Post` at the start of a line. The same goes for the first 3D frame of a 2D game and `Camera3d`. Otherwise their shaders are compiled ahead.
- An error from the graphics card ends the game with a panic.
- See-through meshes that cross or surround each other can blend in the wrong order.

## Physics and replays

- When very many things get a `Seek` in the same frame, they all look for their first way in it. 50 of them on a map of 100 x 100 tiles take about 10 ms. After that they take turns.
- A lift that stops 1 unit above the ground presses a `Walker` under it 0.2 units into the ground.
- Bodies that start inside each other push each other out, and a crowd of them can slide off the edge of a small floor.
- A `Walker` that starts inside something solid moves to the nearest free place, but not out of a model's mesh or a terrain, and not when it's stuck between things on all sides.
- Tall 2D stacks settle into each other: 10 boxes of 10 units lose about 1% of their height and 30 lose about 3.5%. With strong gravity (1,500), an uneven stack of 30 can fall. Stiffer contacts would stop that, but then a pyramid leans and a pile of balls bursts apart when it lands.

## Games and scripting

- `noir check` says ok for an empty or damaged `.wav`, for `view inf 180`, for `Camera3d fov=0` or a `near` above `far`, for an `Animation` with `count=0`, and for a `Body` without a `Collider`.
- `overlap(a, b)` stops the game when one of the two is a ball without a `Sprite`, and `noir check` says ok. Give it a `Sprite`.
- `noir mcp` has no tools for `check`, `test`, `export`, `new` and `rebind`, and `noir_launch` waits without a limit for a game that never gets ready. Use the commands instead.
- Each library of rules asks for a stack of 1 GiB on Linux. How much of it is really used hasn't been measured.
- 20,000 huge rings drawn in one frame take seconds.
- Some example games are thin: Ring and Drift are easy to win, Crossing's home row has no slots to fill, Runner has no finish line, and Loop has no rivals or timer.
- In a web game, a key that comes up while the player is in another tab stays held until it is pressed again. A window on the desktop lets go of every key.

## Not built yet

- Sheen, bending glass and lights from glTF files ([the full list](gltf-models.md))
- Pathfinding around 2D bodies, which only sees solid tiles, and around things that move
- Bounced light
- Online play for more than two players, with a view for each player, or on the web and Android ([what works](api-input.md#two-players-on-one-computer-or-two))
- An inspector that changes values in a running game, and GPU times in the profiler

## Platforms and measurements

- Development happens on Windows. CI tests each push on Windows only. Linux gets the same tests for pull requests, once a week and before a release, without a window. Macs are paused.
