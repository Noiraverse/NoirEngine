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
| `Camera3d` | `x`, `y`, `z`: where it sits; `tx`, `ty`, `tz`: the point it looks at; `fov`: vertical field of view in degrees, at the scene's `view` shape; `near`, `far`: clip distances | 0, 5, 10; 0, 0, 0; 60; 0.1, 1000 |
| `Transform` | `x`, `y`, `z`: position; `yaw`, `pitch`, `roll`: degrees, applied in that order (yaw turns about Y); `scale`: uniform | 0; 0; 1 |
| `Scale` | `x`, `y`, `z`: stretch the mesh along its own axes before it turns, on top of `Transform scale`. Lighting stays right on stretched faces. It doesn't change a `Collider3d`, which has its own size | 1, 1, 1 |
| `Mesh` | `shape`: `cube`, `sphere` or `plane`, each 1 unit across; `file`: a glTF model instead of a shape; `color`; `metallic` and `roughness`, 0 to 1 | cube, none, white; the model's own, or 0 and 1 for shapes |
| `Sun` | the scene's directional light. `x`, `y`, `z`: the direction the light shines in; `ambient`: how much light the shaded side keeps, 0 to 1; `shadows`: whether it casts shadows | -0.4, -1, -0.6; 0.3; true |

## Skinned animation

A glTF model with a skin plays its animations when the entity also has a `Skeleton`:

```
[hero]
Transform
Mesh file=models/hero.glb
Skeleton clip=walk speed=1 looping=true
```

| Component | Fields | Defaults |
|---|---|---|
| `Skeleton` | `clip`: the glTF animation's name, empty for the first one; `speed`: 1 is normal speed; `looping`: wrap around or hold the last frame; `time`: seconds into the clip, advanced each step | first clip, 1, true, 0 |

A system can switch clips by changing `clip` and setting `time` back to 0. Joints follow translation, rotation and scale keys. Cubic-spline keys play as straight lines between their values, and only the file's first skin is used.

## Materials

Surfaces use the glTF metallic-roughness model: `metallic=1` reflects in its own color (gold, copper), `metallic=0` is paint or plastic with a white sheen, and `roughness` runs from mirror-sharp highlights (near 0) to matte (1). glTF models bring their own metallic and roughness factors; setting them on the `Mesh` overrides the whole model. Reflections come from the `Sky`, so metals look best under one.

A `color` with alpha below 255 (`#0000ff60`) makes the whole mesh see-through. See-through meshes draw after the solid ones, from the farthest to the nearest, so their order in the file doesn't matter. The order goes by the middle of each mesh, so two that cross each other, or one inside another, can still blend the wrong way round. They cast full shadows.

## Sky

`Sky` draws a sky behind the meshes and lights them with it: the shaded share of each surface (the sun's `ambient`) takes the color of the sky it faces, so tops pick up the sky and undersides the ground. Without a `Sky` that light is white and the background is the scene's `clear` color.

- `Sky top=#3a6fb0 horizon=#b8cce0 ground=#4a4038` is a gradient (these are the defaults).
- `Sky file=images/sky.png` uses an equirectangular PNG (twice as wide as tall, straight up at the top row) for both the background and the light. The path is relative to the scene.

## Post effects

`Post` anywhere in a 3D scene turns on a finishing chain. The scene renders in HDR with 4x MSAA, so edges are smooth and light brighter than white keeps its detail. Parts brighter than `threshold` (1 is white) glow by `bloom`, and the image is scaled by `exposure` and tone mapped with the ACES curve. Defaults: `Post exposure=1 bloom=0.05 threshold=1`. `bloom=0` keeps HDR and MSAA without the glow. Without `Post`, colors brighter than white clip to white and edges are not smoothed.

## Lights

`Light` on an entity with a `Transform` adds a point or spot light there, on top of the sun:

| Field | Meaning | Default |
|---|---|---|
| `kind` | `point` shines every way; `spot` shines along the transform's forward direction (-Z turned by `yaw` and `pitch`, so `pitch=-90` points down) | point |
| `color`, `intensity` | color and brightness | white, 1 |
| `range` | distance where the light fades to nothing | 10 |
| `angle` | a spot's cone, in degrees from its center | 30 |

The sun casts shadows out to 100 m from the camera (or the camera's `far`, if nearer), in three cascades: sharp up close, coarser farther out. Turn them off with `Sun shadows=false`. A frame uses the first 8 lights and ignores the rest. For a scene lit only by its lamps, point the sun up (`Sun y=1 ambient=0`). Point and spot lights don't cast shadows yet.

A window of any shape shows everything the scene's `view` shape would: a wider one shows more at the sides, a taller one more above and below.

The first `Camera3d` and the first `Sun` count; without a `Sun` the default light is used. A `Mesh` without a `Transform` sits at the origin. Solid meshes are drawn with one draw call per shape, so 100,000 cubes, each its own entity, take about 9 ms a frame with shadows on the exam machine. Built-in shapes outside the camera's view are skipped before they reach the GPU; glTF models are always drawn for now.

`Lod distance=20 shape=cube` (or `file=models/rock_low.glb`) next to a `Mesh` draws that cheaper mesh instead once the camera is more than `distance` away.

## Physics

Give a 3D entity `Body` and `Collider3d` and it falls, stacks and collides, on Rapier 3D with the same cross-platform determinism as 2D. Units are meters and gravity is 9.81 m/s² down.

```
[floor]
Transform y=-0.5
Body kind=fixed
Collider3d w=40 h=1 d=40
[crate]
Transform y=4 yaw=20
Mesh shape=cube color=#d06040
Body
Collider3d
```

`Collider3d` takes `shape=box` with `w`, `h`, `d` (default 1 each), or `shape=ball` with `r` (default 0.5), plus `restitution`, `friction`, `density` and `sensor`. Moving bodies write their position and rotation back to `Transform` every frame, and a game that sets a body's `Transform` moves it there. The collider sets the physical size and the mesh's `scale` the drawn size, so keep them matching: a 40 m floor box needs a separate `plane` mesh with `scale=40`, since `scale` is uniform.

A `Velocity3d x=0 y=0 z=-5` starts a body moving, in meters a second. Setting it from code changes a dynamic body's speed, and every frame it holds the body's real one. A kinematic body moves by it. Bodies work without one.

From code, in `noir_physics::space3d`:

- `push(world, e, [x, y, z])` kicks a dynamic body with an impulse in kilogram meters per second, so a heavy body gains less speed. Call it each frame with a small impulse for a steady force. It returns `false` if `e` isn't a dynamic 3D body.
- `velocity(world, e)` is the speed of any 3D body, with or without a `Velocity3d`.
- `raycast(world, from, dir, max, skip)` returns the nearest collider as a `Hit3d` (`entity`, `point`, `normal`, `distance`). `skip` is an entity to look past, usually the one that shoots. Sensors don't count.
- `ballcast(world, from, r, dir, max, skip)` does the same with a ball of radius `r`.

3D touches are in the same `noir_physics::Contacts` resource as the 2D ones, and a `Collider3d` with `sensor=true` reports them without pushing anything:

```rust
use noir_core::prelude::*;
use noir_physics::{Contacts, space3d};

fn jump_pad(world: &mut World) {
    let Some(pad) = find(world, "pad") else { return };
    let on = world.resource::<Contacts>().map_or(Vec::new(), |c| c.started_with(pad));
    for e in on {
        space3d::push(world, e, [0.0, 6.0, 0.0]);
    }
}
```

To fix one 3D entity to another, such as a gun to a hand, use [`Parent`](api-2d.md#attaching-entities). Not yet: 3D joints and a character controller.

## Moving the camera

Add `Orbit` or `FirstPerson` next to a `Camera3d` and it moves with held actions. Bind the actions with `bind` lines as usual.

- `Orbit follow=player distance=10 yaw=0 pitch=25 turn=90` circles a target: the entity named in `follow`, or the camera's own `tx`, `ty`, `tz`. `left` and `right` change `yaw`, `up` and `down` change `pitch`, at `turn` degrees a second. Each action field names the action to read, `left=left` by default; set one empty (`up=`) to ignore it.
- `FirstPerson speed=5 turn=90` walks the camera on the ground plane. `forward`, `back`, `left` and `right` default to the actions up, down, left and right; `turn_left` and `turn_right` turn it. `yaw` 0 looks toward -Z, and `pitch` tilts the view up.

A game can also set `Camera3d` fields itself every frame.

## glTF models

`Mesh file=models/ship.glb` draws a glTF 2.0 model: a `.glb`, or a `.gltf` with its buffers embedded or in files beside it. Every triangle mesh in the file's default scene is drawn, with the node transforms applied and each material's base color times any vertex colors. A PNG or JPEG base color texture is sampled per pixel, with mipmaps and the wrap and filter modes the file asks for, so a low-poly model keeps its texture detail and pixel art stays sharp. A mesh without normals gets flat faces.

Materials can be `doubleSided`, cut out by alpha (`MASK`) or see-through (`BLEND`). Cut-out parts still cast the shadow of their whole shape. In a file with a skin, a mesh without one follows its node, so a sword under a hand joint moves with the hand. Saving the model file while the game runs swaps it in; after editing a texture or `.bin` beside it, save the model too.

The loader reads `KHR_texture_transform` and `KHR_mesh_quantization`. `KHR_materials_unlit` models show their colors without lighting, and `KHR_materials_emissive_strength` makes glowing parts brighter. A file that requires a compression extension, such as Draco or meshopt, is an error naming the extension. `color` tints the whole model, so leave it white to keep the file's colors. The path is relative to the scene file, a missing file is an error when the scene loads, and `noir export` copies the `models/` folder.

Normal, metallic-roughness, occlusion and emissive textures are used too. A glowing part doesn't light what's around it, but it blooms with `Post`. One of these textures that uses another UV set or texture transform than the base color is left out.
