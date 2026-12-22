# Known issues

NoirEngine is early and has open bugs. This page lists the main ones, mostly from a review of v0.0.94. Each fix removes its line here and gets an entry in the [changelog](../CHANGELOG.md).

Only open scenes, models and save files that you trust. The engine doesn't check every value in them yet, and a bad one can crash or hang it.

## Files and saves

- The web and Android players don't load includes, tilemaps or sound. A web export of a scene that uses `include` shows a black page.
- The scene example in [api.md](api.md) doesn't load as written, because comments must be on their own line.

## 3D drawing

- See-through meshes that cross or surround each other can blend in the wrong order, and cut-out textures cast the shadow of their whole shape.
- Only a glTF file's first skin is used, and `KHR_materials_unlit` models are lit.

## Physics and replays

- Bodies that start inside each other shoot apart, sometimes far enough to slide off the edge of a floor.
- Tall 2D stacks settle into each other: 10 boxes lose about 2% of their height and 30 lose about 6%. Making contacts stiffer stops that, but then a pile of balls bursts apart when it lands.
- A 2D kinematic body that moves further than its own thickness in one frame can pass through a dynamic one without pushing it.
- A replay recorded while a scene reloads doesn't match when played back.

## Games and scripting

- Some example games are thin: Ring and Drift are easy to win, Crossing's home row has no slots to fill, Runner has no finish line, and Loop has no rivals or timer.
- The control channel's `query` reads only `Position` and `Velocity`, and it can't change values.
- `Angle` isn't in the Rust prelude, although the docs say the built-in components are.

## Not built yet

- Switching scenes, or spawning prefabs while a game runs
- Parent and child entities
- A character controller, and contacts, sensors and raycasts in 3D
- Images on tilemaps, which draw colored squares for now
- An inspector, debug drawing and a profiler

## Platforms and measurements

- Development happens on Windows. CI runs the tests and the exam's replay checks on Windows, Linux and macOS, but the windowed and GPU checks run only on Windows.
