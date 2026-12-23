# Known issues

NoirEngine is early and has open bugs. This page lists the main ones, mostly from a review of v0.0.94. Each fix removes its line here and gets an entry in the [changelog](../CHANGELOG.md).

Only open scenes, models and save files that you trust. The engine doesn't check every value in them yet, and a bad one can crash or hang it.

## Files and saves

- Nobody has heard sound from an Android export yet. In the emulator it starts, stops in the background and restarts without errors, but that machine had no audio.

## 3D drawing

- See-through meshes that cross or surround each other can blend in the wrong order, and cut-out textures cast the shadow of their whole shape.

## Physics and replays

- Bodies that start inside each other shoot apart, sometimes far enough to slide off the edge of a floor.
- Tall 2D stacks settle into each other: 10 boxes lose about 2% of their height and 30 lose about 6%. Making contacts stiffer stops that, but then a pile of balls bursts apart when it lands.
- A 2D kinematic body that moves further than its own thickness in one frame can pass through a dynamic one without pushing it.

## Games and scripting

- Some example games are thin: Ring and Drift are easy to win, Crossing's home row has no slots to fill, Runner has no finish line, and Loop has no rivals or timer.
- The control channel can read any component with `query` but can't change values, and `step`'s `watch` returns only position and velocity.

## Not built yet

- Sheen, bending glass, morph animations and lights from glTF files, and files compressed with Draco, meshopt or KTX2 ([the full list](gltf-models.md))
- Pathfinding in 3D, or around anything but solid tiles
- Bounced light, and shadows from 2D lights
- Online play for more than two players, with a view for each player, or on the web and Android ([what works](api-input.md#two-players-on-one-computer-or-two))
- An inspector that changes values in a running game, and GPU times in the profiler

## Platforms and measurements

- Development happens on Windows. CI tests each push on Windows only. Linux gets the same tests for pull requests, once a week and before a release, without a window. Macs are paused.
