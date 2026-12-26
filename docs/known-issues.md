# Known issues

NoirEngine is early and has open bugs. This page lists the main ones. Each fix removes its line here and gets an entry in the [changelog](../CHANGELOG.md).

Only open scenes, models and save files that you trust. The engine doesn't check every value in them yet, and a bad one can crash or hang it.

## Gone with the engine in Rust

v0.0.355 was the last version with these. The [roadmap](roadmap.md) has the order in which they come back.

- Exports for the web and Android, and touch controls
- `--control`, which let a script or an agent drive a running game, and `noir mcp`
- Two players over the network
- `--profile`, the debug view (`--debug` and F3), and `noir exam`
- A change in a scene or a picture that shows in the running game without starting it again
- Skies from a picture, and pictures for bumps, metal, shade and glow on models
- A gentle end when the graphics card fails

## Files and saves

- A desktop export copies files of kinds it doesn't know, such as `password.key`, without a word. Look through the folder before you share it.
- An export leaves out folders of the game whose names begin with `dist`, such as `distance`, without a word. Give such a folder another name.
- `bindings.txt` keeps the keys of every action, so a new version of a game can't add a key to an action for players who changed one.
- `Clips` and `Emitter` aren't kept whole in a save yet.

## Speed

- After a change in a scene or in the fields of a component, `noir run` starts the game again. Only a change in the rules lets it go on.
- A hash of the state takes longer than with the engine in Rust, about 25 ms for 20,000 things on a Ryzen 7 5700X3D. Only recordings and the end of a run have them.
- On an Intel UHD 770, 20,000 moving squares took 0.61 ms a frame in a window with v0.0.367, and 0.51 ms with the engine in Rust. The slowest 1% of frames took up to 20% longer in `kart`, and in some runs also in `shards` and `range`. v0.0.369 hands less to the graphics card, but nobody has measured it there yet. [The numbers](../bench/engine/README.md).

## Drawing and sound

- See-through meshes that cross or surround each other can blend in the wrong order.
- A sound plays in the middle, wherever its thing is on the screen.
- Models with shapes that blend, and those packed by Draco or with KTX2 pictures, have hardly been tried.

## Physics and replays

- Bodies that start inside each other push each other out, and a crowd of them can slide off the edge of a small floor.
- A rope of several links swings differently than in versions before v0.0.356.

## Games and rules

- `noir check` says ok for an empty or damaged `.wav`, for `view inf 180`, for `Camera3d fov=0` or a `near` above `far`, for an `Animation` with `count=0`, and for a `Body` without a `Collider`.
- `overlap(a, b)` stops the game when one of the two is a ball without a `Sprite`, and `noir check` says ok. Give it a `Sprite`.
- Some example games are thin: Ring and Drift are easy to win, Crossing's home row has no slots to fill, Runner has no finish line, and Loop has no rivals or timer.

## Platforms

- Games have a window on Windows with x64 only. Linux plays them without one. Macs and ARM are paused.
