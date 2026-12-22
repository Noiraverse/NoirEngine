# Known issues

NoirEngine is early and has open bugs. This page lists the main ones, mostly from a review of v0.0.94. Each fix removes its line here and gets an entry in the [changelog](../CHANGELOG.md).

Only open scenes, models and save files that you trust. The engine doesn't check every value in them yet, and a bad one can crash or hang it.

## Files and saves

- Saving a scene or a game adds a layer of quotes to text fields each time, and some saved scenes won't load again.
- Some out-of-range numbers in scene and sound files crash or hang the engine instead of giving an error.
- Prefabs in subfolders don't work everywhere. A nested `include` is looked up from the top scene's folder, and `noir export` copies only the top-level scenes.
- The web and Android players don't load includes, tilemaps or sound. A web export of a scene that uses `include` shows a black page.
- The scene example in [api.md](api.md) doesn't load as written, because comments must be on their own line.

## Physics and replays

- Bodies that start out overlapping can be pushed through a fixed floor.
- A replay checks only the checkpoints that fall on its regular interval. Any others are skipped without a warning.
- A replay recorded while a scene reloads doesn't match when played back.

## Games and scripting

- In Ring, the FPS arena, firing works only on every 15th frame.
- The control channel's `query` reads only `Position` and `Velocity`, and it can't change values.
- `Angle` isn't in the Rust prelude, although the docs say the built-in components are.

## Not built yet

- Switching scenes, or spawning prefabs while a game runs
- Parent and child entities
- A character controller, and contacts, sensors and raycasts in 3D
- Images on tilemaps, which draw colored squares for now
- An inspector, debug drawing and a profiler

## Platforms and measurements

- Development and testing happen on Windows. On Linux the engine builds and the examples run, but at v0.0.99 two tests failed because Windows-style paths aren't refused there. macOS is untested.
- Some speed and size numbers in the README are from older versions. The review measured a 15.6 MB binary and clean builds of 121 to 123 s, against the 14.0 MB and 114 s listed.
