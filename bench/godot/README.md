# Godot's own benchmarks in NoirEngine

Godot's developers keep [a set of benchmarks](https://github.com/godotengine/godot-benchmarks) to see when Godot gets slower. `run.py` plays 17 of its scenes in Godot 4.8 and in NoirEngine, in turns, and prints the times next to each other.

**The numbers here are from the engine in Rust, which ended with v0.0.355.** The scenes without a window need times that the new engine doesn't give yet.

```
noira run engine/build.na
python bench/godot/run.py                  # everything, about half an hour
python bench/godot/run.py --only physics   # the scenes with this in their name
python bench/godot/run.py --steps-only     # without a window, for a computer without a graphics card
```

It needs Python and nothing else. The first run downloads Godot and the benchmarks from GitHub, about 250 MB, into `build/godot`. Close other programs first and leave the windows alone. `--json FILE` saves every number.

## How it's done

- Godot runs its own scripts, unchanged, in its official release player. `fair.gd` only starts them and looks at the clock. NoirEngine's scenes are made from the places, colors, speeds and shapes that Godot's scripts choose, so both have the same things in the same places.
- Physics: 600 steps of 1/60 second without a window. NoirEngine's time is all of its systems, Godot's is the time from one step to the next.
- Drawing: a window of 1920 x 1080 without vsync. Each frame takes one step of 1/60 second in both, so both show the same moment. The first 60 frames don't count. The table has the mean, the slowest 1% and the slowest frame.
- Godot uses Forward+, its own choice for computers. `--godot-renderer gl_compatibility` tries its simpler one.

## What isn't the same

- **Physics in general.** The engines solve contacts in different ways and with different settings, so the piles don't look the same after a few seconds. Godot slows everything down a little in the air (damping), and NoirEngine doesn't. Godot's walls have no end, and NoirEngine's are large boxes with their tops in the same place. The gravity in 3D is 9.8 in Godot and 9.81 in NoirEngine.
- **Bunnies.** A script moves each one. In Godot that's GDScript, and in NoirEngine it's rules in Noira, which become machine code. That difference is a part of the result.
- **Meshes.** The shapes are Godot's, saved as models. In Godot the culling scenes test how fast it finds what the camera can't see.
- **Shadows.** Godot's sun has four shadow maps for different distances, and NoirEngine's has three, up to 100 m.
- **Particles.** Godot's come from `CPUParticles2D`, which works on the processor as NoirEngine's emitters do. Their sizes and places aren't the same to the pixel.

## What can't be compared

These benchmarks of Godot have no fair counterpart, so they're left out:

| Godot's benchmark | Why |
|---|---|
| Physics with capsules in 2D: areas, characters and rays | NoirEngine has no capsules in 2D |
| Many lights, and culling with lamps or spots | NoirEngine has 8 lamps and spots at once, and they cast no shadows |
| Lights in 2D with textures | NoirEngine has 16 lights in 2D, without textures |
| Particles on the graphics card | NoirEngine's are all on the processor |
| Animated characters with blend trees | NoirEngine plays and blends clips, without trees or state machines |
| Labels with much text | Godot shapes the text of every script, and NoirEngine draws letter by letter |
| Polygons and drawn shapes in 2D | NoirEngine draws boxes, balls and pictures |
| HLOD, SDFGI, lightmaps and the large 3D scenes made for them | NoirEngine doesn't have those |
| Collision with triangle meshes | Godot's test makes shapes that NoirEngine reads from a model |
| Nodes, strings, arrays, signals, GDScript and C# | They test Godot's own parts. Programs in Noira are compared in [bench/languages](../languages) |
| Navigation and tweens | NoirEngine has no navigation mesh, and Godot's tween test measures how fast tweens are made |
