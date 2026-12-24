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
| `Mesh` | `shape`: `cube`, `sphere` or `plane`, each 1 unit across; `file`: a glTF model instead of a shape; `color`; `metallic` and `roughness`, 0 to 1; `lit`: with `false` it shows its plain color in the dark too, as a lamp, a screen or a ghost does | cube, none, white; the model's own, or 0 and 1 for shapes; true |
| `Sun` | the scene's directional light. `x`, `y`, `z`: the direction the light shines in; `ambient`: how much light the shaded side keeps, 0 to 1; `shadows`: whether it casts shadows; `color` and `intensity`: its color and brightness, such as `color=#8090c0 intensity=0.3` for a moon | -0.4, -1, -0.6; 0.3; true; white, 1 |

## Skinned animation

A glTF model plays its animations when the entity also has a `Skeleton`. That goes for a character with a skin, for a model with moving parts, such as a windmill, and for one whose shape changes (morph targets), such as a face that smiles or a flag in the wind:

```
[hero]
Transform
Mesh file=models/hero.glb
Skeleton clip=walk speed=1 looping=true
```

| Component | Fields | Defaults |
|---|---|---|
| `Skeleton` | `clip`: the glTF animation's name, empty for the first one; `speed`: 1 is normal speed; `looping`: wrap around or hold the last frame; `time`: seconds into the clip, advanced each step | first clip, 1, true, 0 |

To play them by name from rules, and to know when one is over, use [`Clips`](noira-time.md#animations-by-name) instead of a `Skeleton`.

A system can switch clips by changing `clip` and setting `time` back to 0. It plays the translation, rotation and scale of joints and parts, and how much of each morph target there is, with steps, straight lines or curves between the keys. A mesh can have up to 1,024 morph targets. One that no animation of the file blends keeps the shape it starts with.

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
| `shadows` | whether meshes in its way cast shadows. The mesh of the same entity doesn't, so a lamp can have its light in the middle. Give that mesh `lit=false`, or the lamp itself looks dark | false |

The sun casts shadows out to 100 m from the camera (or the camera's `far`, if nearer), in three cascades: sharp up close, coarser farther out. Turn them off with `Sun shadows=false`. A frame uses the first 8 lights and ignores the rest. For a scene lit only by its lamps, turn the sun off with `Sun intensity=0`. Its `ambient=0.05` then says how much you see where no lamp shines.

A point light with `shadows=true` looks six ways and a spot one way, and each way draws the meshes near it once more. Up to 16 ways fit in a frame, so two point lights and four spots, for example. The lights nearest to the camera get theirs first, and those that light nothing on the screen don't count.

A window of any shape shows everything the scene's `view` shape would: a wider one shows more at the sides, a taller one more above and below.

The first `Camera3d` and the first `Sun` count; without a `Sun` the default light is used. A `Mesh` without a `Transform` sits at the origin. Solid meshes are drawn with one draw call per shape, so 100,000 cubes, each its own entity, take about 9 ms a frame with shadows on the exam machine. Meshes outside the camera's view are skipped before they reach the GPU, except models with a skeleton.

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

`Collider3d` takes `shape=box` with `w`, `h`, `d` (default 1 each), `shape=ball` with `r` (default 0.5), or `shape=capsule` with `r` (0.3) and the whole height `h` (1.8), plus `restitution`, `friction`, `density` and `sensor`. As in 2D, the higher `restitution` and the lower `friction` of two that touch count. Moving bodies write their position and rotation back to `Transform` every frame, and a game that sets a body's `Transform` moves it there. The collider sets the physical size and the mesh's `scale` the drawn size, so keep them matching: a 40 m floor box needs a separate `plane` mesh with `scale=40`, since `scale` is uniform.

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

To fix one 3D entity to another, such as a gun to a hand, use [`Parent`](api-2d.md#attaching-entities). To let the two move against each other, use a joint.

From rules in Noira, and without code of your own, [`Touches`](noira-touch.md#what-touches-what-in-3d) says what a 3D thing touches.

### Joints

A `Joint3d` ties its entity's body to the body named `to`:

```
[frame]
Transform y=1
Body kind=fixed
Collider3d w=0.1 h=2 d=0.1
[door]
Transform x=0.6 y=1
Body
Collider3d w=1 h=1.9 d=0.1
Joint3d kind=revolute to=frame x=-0.55 ay=1 min=-90 max=90
```

- `kind=revolute` (the default) is a hinge that turns about one line: doors, wheels, levers.
- `kind=ball` turns any way: chains, ropes, hanging lamps.
- `kind=prismatic` slides along one line without turning: drawers, pistons.
- `kind=fixed` welds the two together.

`x`, `y`, `z` place the pivot, measured from this body's center. The matching point on the other body is wherever that lands in the scene, or `tx`, `ty`, `tz` from its center. `ax`, `ay`, `az` give the hinge line or the direction of travel in the other body's frame, straight up if you leave them out. `min` below `max` limits a hinge's angle in degrees or a slider's travel in meters, counted from where the bodies start. Two jointed bodies don't collide with each other. Remove the component to let go.

A lamp, a pendulum or a door on one joint to a `fixed` body swings on until something touches it. In a chain, the links slow each other down, so a rope calms down after a while.

### A walking character

A `Walker` moves a 3D character: it walks, jumps, slides along walls, climbs steps and slopes, rides moving platforms and shoves loose bodies. It needs a kinematic body and a collider:

```
bind up W Up
bind down S Down
bind left A Left
bind right D Right
bind jump Space
[ground]
Transform y=-0.5
Body kind=fixed
Collider3d w=20 h=1 d=20
[player]
Transform y=1
Body kind=kinematic
Collider3d shape=capsule r=0.3 h=1.8
Walker speed=4 jump=6
```

| Field | Default | Meaning |
|---|---|---|
| `speed` | 4 | Walking speed in meters a second |
| `jump` | 6 | Speed at takeoff. 6 reaches 1 m. Letting go early makes a shorter jump |
| `gravity` | 18 | Its own gravity. Higher feels snappier |
| `step` | 0.3 | Tallest step it climbs, in meters |
| `slope` | 45 | Steepest ground it climbs, in degrees |
| `turn` | 720 | Degrees a second it turns to face where it goes, 0 for never. Models should look along +Z, as glTF asks |
| `eyes` | 0 | Above 0, holds the `FirstPerson` camera this far above its center |
| `forward`, `back`, `left`, `right`, `leap` | `up`, `down`, `left`, `right`, `jump` | Input actions. Empty turns one off |
| `go_x`, `go_z` | 0 | A direction in the world to walk, for code to set |

Forward is away from the camera, so an `Orbit` camera that follows the player works as it is. The left stick walks it too. A jump still works a few frames after leaving a ledge, and a press just before landing counts. For first person, set `eyes=0.7` on the walker, and give the camera `FirstPerson speed=0` so the keys don't move it twice.

For characters that code walks, empty the actions and set `go_x` and `go_z` each frame. `grounded()` says whether it stands on something:

```rust
use noir_core::prelude::*;
use noir_core::space::Transform;
use noir_physics::walker::Walker;

fn guard(world: &mut World) {
    let (Some(guard), Some(player)) = (find(world, "guard"), find(world, "player")) else { return };
    let (Some(&a), Some(&b)) = (world.get::<Transform>(guard), world.get::<Transform>(player)) else { return };
    if let Some(w) = world.get_mut::<Walker>(guard) {
        (w.go_x, w.go_z) = (b.x - a.x, b.z - a.z);
    }
}
```

A walker is kinematic, so nothing pushes it. Jumping off a moving platform leaves the platform's speed behind.

### Finding a way in 3D

`Seek` walks a `Walker` to another thing: around walls, up ramps and stairs, over bridges, and never over an edge that it can't get back from. It needs no code:

```
[guard]
Transform x=8 y=0.9
Body kind=kinematic
Collider3d shape=ball r=0.45
Walker speed=2.5
Mesh shape=sphere color=#d06040
Seek target=player stop=1.5
```

It walks at the walker's own `speed`, so leave out the one of `Seek`. `stop` and `every` are the same [as in 2D](api-2d.md#finding-a-way). A walker with a `Seek` doesn't listen to the keys, also while its `target` is empty. To let it chase only a player who is near, set the target in rules:

```noira
on tick
  for guard in all Guard
    if distance(guard, player) < 8
      guard.Seek.target = "player"
    else
      guard.Seek.target = ""
```

- Only things with `Body kind=fixed` and a `Collider3d` count as walls and floors. Crates, doors on hinges and other walkers don't block the way, and it doesn't ride lifts. When something fixed is moved, made or destroyed, the next look sees it.
- `Seek.stuck` is true while there is no whole way. It then goes as near as it can and keeps looking.
- It walks and doesn't jump. A gap has to be a bit wider than the walker, about 10% or more.
- A search takes from 0.01 ms on open ground to about 10 ms in a large maze. With many seekers in a maze, raise `every`.

From code, `noir_physics::nav3d::way(world, walker, [x, y, z])` returns the points to walk through, and whether they lead the whole way.

## Moving the camera

Add `Orbit` or `FirstPerson` next to a `Camera3d` and it moves with held actions. Bind the actions with `bind` lines as usual.

- `Orbit follow=player distance=10 yaw=0 pitch=25 turn=90` circles a target: the entity named in `follow`, or the camera's own `tx`, `ty`, `tz`. `left` and `right` change `yaw`, `up` and `down` change `pitch`, at `turn` degrees a second. Each action field names the action to read, `left=left` by default; set one empty (`up=`) to ignore it.
- `FirstPerson speed=5 turn=90` walks the camera on the ground plane. `forward`, `back`, `left` and `right` default to the actions up, down, left and right; `turn_left` and `turn_right` turn it. `yaw` 0 looks toward -Z, and `pitch` tilts the view up.

With a `Mouse` in the scene, both turn with the mouse as well. [More about it](noira-screen.md#looking-around-with-the-mouse).

A game can also set `Camera3d` fields itself every frame.

## glTF models

`Mesh file=models/ship.glb` draws a glTF 2.0 model: a `.glb`, or a `.gltf` with its buffers embedded or in files beside it. Every triangle mesh in the file's default scene is drawn, with the node transforms applied and each material's base color times any vertex colors. A PNG, JPEG, WebP or KTX2 base color texture is sampled per pixel, with mipmaps and the wrap and filter modes the file asks for, so a low-poly model keeps its texture detail and pixel art stays sharp. A mesh without normals gets flat faces.

Materials can be `doubleSided`, cut out by alpha (`MASK`) or see-through (`BLEND`). Cut-out parts, such as leaves and fences, cast a shadow with the same holes. In a file with a skin, a mesh without one follows its node, so a sword under a hand joint moves with the hand. Saving the model file while the game runs swaps it in; after editing a texture or `.bin` beside it, save the model too.

The loader reads `KHR_texture_transform`, `KHR_mesh_quantization`, `KHR_node_visibility` and `EXT_mesh_gpu_instancing`. Glass (`KHR_materials_transmission`) is see-through and tinted by its color. `KHR_materials_unlit` models show their colors without lighting, and `KHR_materials_emissive_strength` makes glowing parts brighter. Files packed by Draco or meshoptimizer load as they are, and so do KTX2 textures packed by Basis Universal. A file that requires an extension the engine doesn't know is an error naming it, and `noir check` lists models and pictures in them that can't be read. `color` tints the whole model, so leave it white to keep the file's colors. The path is relative to the scene file, a missing file is an error when the scene loads, and `noir export` copies the `models/` folder.

Normal, metallic-roughness, occlusion and emissive textures are used too. A glowing part doesn't light what's around it, but it blooms with `Post`. They can lie on the mesh in two different ways (UV sets or texture transforms), and one that needs a third is left out. [The Khronos sample models](gltf-models.md) shows what else a file may have and how it looks here.
