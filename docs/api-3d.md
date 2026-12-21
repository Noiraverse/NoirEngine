# 3D scenes

A scene with a `Camera3d` draws its `Mesh` entities in 3D. Sprites and text in the same scene draw on top, as a HUD. Y is up.

```
[camera]
Camera3d x=4 y=4 z=8 tx=0 ty=0.5 tz=0
[sun]
Sun x=-0.5 y=-1 z=-0.3 ambient=0.25
[ground]
Transform scale=10
Mesh shape=plane color=#4a6a3a
[box]
Transform x=-1.2 y=0.5 yaw=30
Mesh shape=cube color=#d06040
```

| Component | Fields | Default |
|---|---|---|
| `Camera3d` | `x`, `y`, `z`: where it sits; `tx`, `ty`, `tz`: the point it looks at; `fov`: vertical field of view in degrees; `near`, `far`: clip distances | 0, 5, 10; 0, 0, 0; 60; 0.1, 1000 |
| `Transform` | `x`, `y`, `z`: position; `yaw`, `pitch`, `roll`: degrees, applied in that order (yaw turns about Y); `scale`: uniform | 0; 0; 1 |
| `Mesh` | `shape`: `cube`, `sphere` or `plane`, each 1 unit across; `file`: a glTF model instead of a shape; `color` | cube, none, white |
| `Sun` | `x`, `y`, `z`: the direction the light shines in; `ambient`: how much light the shaded side keeps, 0 to 1 | -0.4, -1, -0.6; 0.3 |

The first `Camera3d` and the first `Sun` count; without a `Sun` the default light is used. A `Mesh` without a `Transform` sits at the origin. Meshes are drawn with one draw call per shape, so 100,000 cubes, each its own entity, take about 7 ms a frame on the exam machine.

## glTF models

`Mesh file=models/ship.glb` draws a glTF 2.0 model: a `.glb`, or a `.gltf` with its buffers embedded or in files beside it. Every triangle mesh in the file's default scene is drawn, with the node transforms applied and each material's base color. `color` tints the whole model, so leave it white to keep the file's colors. The path is relative to the scene file, a missing file is an error when the scene loads, and `noir export` copies the `models/` folder.

Not yet: textures on models, glTF animation, more lights, shadows and camera controls. They are on the exam's to-do list.
