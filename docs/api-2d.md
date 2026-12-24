# 2D camera, lights, particles and tilemaps

These build on the components in [api.md](api.md).

## Camera

Without a camera the view shows the scene's `view` rectangle from (0, 0). A `Camera2d` moves it:

```
[camera]
Camera2d target=hero follow=0.2 zoom=2 left=0 top=0 right=640 bottom=180
```

| Field | Meaning | Default |
|---|---|---|
| `x`, `y` | the point at the middle of the view | 0, 0 |
| `target` | the scene id of an entity to chase; empty stays put | empty |
| `follow` | how much of the distance to the target to close each frame; 1 snaps | 1 |
| `zoom` | 2 shows things twice as big | 1 |
| `left`, `top`, `right`, `bottom` | the view stays inside this box when `right` > `left` (and `bottom` > `top`); a view bigger than the box centers on it | no bounds |
| `shake` | jolts the view by up to this many units, then fades | 0 |
| `fade` | how fast `shake` drops, in units a second | 8 |

A game shakes the screen with `world.get_mut::<Camera2d>(cam).unwrap().shake = 4.0`. The shake comes from a hash of the camera's frame count, not the world's random numbers, so it replays exactly and adding one leaves the game's other randomness alone. `ox`, `oy` and `tick` hold the shake's state. Text moves with the camera like any sprite. For a HUD, anchor it to the screen instead (below).

## HUD and screen shape

A window of any shape shows the whole `view`, never stretched: a wider window widens the view, a taller one makes it taller, both centered on the scene. `Anchor` pins an entity's sprite, text or menu widget to the screen, so the camera doesn't move it and it draws over everything:

```
[score]
Text text="SCORE 0" size=2 color=#ffffff
Anchor x=0 y=0 dx=40 dy=10
```

`x` and `y` pick the point on the screen, 0 to 1 from the left and top edge: `x=1 y=0` is the top-right corner and `x=0.5 y=1` the middle of the bottom edge. `dx` and `dy` offset it in view units. The entity needs no `Position`. Anchored items keep to their edges at 4:3, 16:9 and 21:9, and zooming the camera leaves their size alone.

That point is the middle of the text, so a score that grows would run off the edge. A `Margin` beside the `Anchor` keeps all of it on the screen, at least `size` units (4 without it) from the edges:

```
[lives]
Text text="LIVES 3"
Anchor x=0 y=0
Margin
[score]
Text text="SCORE 0"
Anchor x=1 y=0
Margin size=6
```

`LIVES 3` starts in the top left corner here, and the score ends in the top right one and grows to the left.

## Menus

`Button`, `Slider` and `List` widgets sit centered on their `Position`. A label is plain `Text`.

```
[play]
Position x=160 y=48
Button text="PLAY" w=60 h=14
[volume]
Position x=160 y=80
Slider w=80 h=8 min=0 max=1 value=0.5 step=0.1
[level]
Position x=160 y=126
List items="EASY|NORMAL|HARD" w=80 h=12 selected=0
```

A [`Field`](noira-screen.md#typing) is a box to type in. It has `text`, `hint`, `most` 16, `w` 100, `h` 14, `size` 1 and `entered`. For texts of several lines there is [`Paragraph`](noira-screen.md#longer-texts), with `width`, `align`, `speed`, `shown` and `done`.

One widget has the focus, at first the earliest in the file, and it draws with a white outline. Up and Down (or the pad's d-pad) move the focus, stepping through a list's rows on the way. Left and Right move a slider by `step`. Enter, Space or PadA press a button. The mouse focuses whatever it is over: a click presses a button or picks a list row, and holding the button down on a slider drags it. These are the actions `ui_up`, `ui_down`, `ui_left`, `ui_right`, `ui_ok` and `ui_click`. Every scene gets those keys unless it binds the actions itself, so a menu that game code adds works too, and players can rebind them like any action. Rebinding a game action to one of their keys leaves the menu its keys.

A game reads the results from the components. `Button.pressed` is true for the one frame the button was pressed, and `clicks` counts every press. A slider has `value` and a list has `selected`. Every widget also has `focus`, `off` and `hidden`. `focus` is true on the one with the focus, and setting it to true moves the focus there, in the scene or while the game runs. A widget with `off=true` is drawn darker and does nothing, and one with `hidden=true` isn't there at all. A menu with several pages gives each part a `Page on="title pause"`, and one thing a `Pages now=title` that says which page is open ([an example](noira-screen.md#menus)). In a level whose camera moves, give each widget an `Anchor` in place of a `Position`. The menu then stays on the screen, over everything, and the mouse finds it there: `Anchor x=0.5 y=0.5 dy=-20` is 20 units above the middle.

## Lights

A `Light2d` at an entity's `Position` lights the scene. Once a scene has one, sprites and tiles show only an ambient share of their color, plus light from each lamp that fades to nothing at its radius. Text and particles stay fully lit, so HUDs and sparks read in the dark.

```
[torch]
Position x=80 y=60
Light2d radius=48 intensity=1 color=#ffd090

[night]
Lighting2d ambient=0.1
```

| Component | Fields | Defaults |
|---|---|---|
| `Light2d` | `radius` in world units; `intensity`; `color`; `shadows`: whether a `Shadow` stops it | 64, 1, white, true |
| `Shadow` | `round`: a circle and not a box; `depth`: how many units the light still gets into the thing | false, 6 |
| `Lighting2d` | `ambient`: the share of color kept away from every light, 0 to 1 | 0.15 |

A lit point gets ambient plus, for each light, its color times intensity times (1 - distance/radius)². Up to 16 lights draw at once, the ones nearest the view's center. Moving a light is moving its entity.

Give a thing a `Shadow`, and the lights stop at it. A sprite casts the shadow of its box, also when it's turned, and a tilemap that of its `solid` tiles:

```text
[walls]
Position
Tilemap file=levels/cave.txt tile=8 legend="##a0785a .#8f9bb0" solid="#"
Shadow
[crate]
Position x=120 y=110
Sprite w=16 h=16 color=#c9a15a
Shadow
[hero]
Position x=90 y=90
Sprite w=8 h=8 color=#7fd1ae
Shadow
Light2d radius=120 color=#ffe0b0
```

- The side toward the light stays bright for `depth` units, so walls can be seen. With `depth=0` the whole thing is dark.
- A light shines out of the thing that it is in, so the hero above can carry one, and a torch can hang in a wall. Others still get a shadow from the hero.
- The floor has to be drawn under the light too. Here the map draws it, with the `.` in its `legend`.
- Each light with shadows takes about 0.1 to 0.3 ms of the processor in every frame.
- To hide something in the dark, such as a ghost, it only has to be a sprite: what no light reaches is drawn with `ambient` alone.

## Lines and rings

`Line x=30 y=0 w=2 color=#ffd166` draws from a thing to the point `x`, `y` away, and `Ring r=20 w=2 part=1 color=#ffffff` a circle around it, or a part of one. [How they work](noira-screen.md#lines-and-rings).

## Animations by name

`Clips list="idle=0-1/30 run=2-5/6 hit=8-10/5!" play=idle` beside an `Image` names the animations of a sheet, and changing `play` switches. It works for models too. [How it works](noira-time.md#animations-by-name).

## Particles

An `Emitter` sprays small square particles from its entity's `Position`:

```
[sparks]
Position x=160 y=90
Emitter rate=60 life=0.8 speed=50 angle=-90 spread=60 gravity=120 start=#ffd060 end=#ff402000
```

| Field | Meaning | Default |
|---|---|---|
| `rate` | new particles per second | 30 |
| `burst` | particles made at once on the first frame it is on | 0 |
| `life` | seconds each particle lives | 1 |
| `speed`, `jitter` | starting speed; `jitter` 0.5 varies it by up to half | 40, 0 |
| `angle`, `spread` | direction in degrees (0 right, -90 up) and the cone around it | -90, 360 |
| `gravity` | downward pull, units per second squared | 0 |
| `size` | particle size in world units | 2 |
| `start`, `end` | color at birth and at death, alpha included | white, clear white |
| `on` | set to `false` to stop making new ones | true |
| `seed` | changes the random spread | 1 |

Particles draw over sprites and under text. They live inside the emitter rather than as entities, so 100,000 cost about 10 ms a frame to update and draw. A game turns an emitter off with `world.get_mut::<Emitter>(e).unwrap().on = false`, and live particles finish their lives.

## Tilemaps

A `Tilemap` draws a grid of tiles from a text file. Its `Position` is the map's top-left corner.

```
[level]
Position x=0 y=0
Tilemap file=levels/one.txt tile=8 legend="=#5b6ea8 ^#e05a5a" solid="="
```

- `file`: the map, relative to the scene file. Each line is a row and each character a tile. Put maps in `levels/`, because `noir export` copies that folder.
- `tile`: tile size in world units (default 8).
- `legend`: a character followed by its color, one entry per character. A character missing from the legend, such as `.` or a space, is empty.
- `solid`: the characters that block movement.
- `image`, `cols`, `rows`: a sheet of tile pictures, `cols` by `rows` equal cells. A legend entry then picks a cell with `@`, counting from 0 along each row: `=@3` draws cell 3, and `=@3#ff8080` tints it. Entries with only a color still draw plain squares.
- `things`: characters that become things, as in `things="o=coin.scene"`: each is made from that scene file, in the middle of its tile, when the map comes in.

```
[ground]
Position x=0 y=0
Tilemap file=levels/one.txt tile=8 image=images/tiles.png cols=4 rows=2 legend="=@0 ^@5 ~#3050a0" solid="="
```

A map can also be one from the editor [Tiled](noira-grids.md#maps-from-tiled): `Tilemap file=levels/one.tmx layer=ground solid="#"`. It has its own pictures, so it needs no `legend` and no `image`.

A map without a `file` draws the [`Board`](noira-grids.md#boards) on the same thing. Rules in Noira [read and change tiles](noira-grids.md) with `tile` and `set_tile`.

Tiles draw under sprites, and only the tiles inside the view are drawn.

To let physics objects land on the solid tiles, add `Body kind=fixed` and no `Collider`:

```
[level]
Position x=0 y=0
Tilemap file=levels/one.txt tile=8 legend="=#5b6ea8" solid="="
Body kind=fixed

[crate]
Position x=60 y=10
Body
Collider w=6 h=6
Sprite w=6 h=6 color=#e0a050
```

Of two things that touch, the higher `restitution` and the lower `friction` count. Tiles have 0 and 0.5, so an object with `friction=0` slides along walls and floors. A contact names the map, not the tile.

Without physics, `noir_core::tilemap::solid(world, x, y, w, h)` says whether the box centred at (x, y) touches a solid tile, and `tilemap::hits(world, x, y, w, h, "^")` checks for any of the given characters, for example spikes. A box resting exactly on a tile does not count as touching it.

## What touches what

`Touches` on a thing with a `Body` and a `Collider` says what it touches, in 2D and 3D. A tilemap with a `Body` can have one too. The engine fills in every field after physics, so rules in Noira and in Rust only read them:

```
[coin]
Position x=80 y=28
Body kind=fixed
Collider shape=ball r=3 sensor=true
Touches
```

| Field | Meaning |
|---|---|
| `thing` | what it touches: the newest one that is still there, or nothing |
| `count` | how many things it touches |
| `started`, `ended` | whether a touch began or ended in this frame |
| `hit` | how fast the two came together when the touch began, in units a second, and 0 in all other frames. Of several at once, the hardest. For something solid, only the speed toward it counts, and for a `sensor` all of it. A map also counts when another part of it is reached |
| `below`, `above`, `left`, `right` | whether something solid is on that side of it. In 3D, `below` is toward the ground, and left and right go along `x` |

Put `Touches` on the many, such as each coin or enemy, rather than on the player. `thing` holds only one, so a player who stands on the ground and touches two coins would miss one. A `sensor` counts for everything but the four sides. Two bodies only touch when one of them is dynamic or a sensor.

## What is in the way

`Ray x=0 y=150` is a line that ends at the first collider, and `Sight target=hero range=90 angle=80` says in `sees` whether nothing solid is between two entities. The engine fills them in after each step, in 2D and 3D. [Their fields and an example](noira-touch.md#what-is-in-the-way).

## Finding a way

`Seek` walks an entity to another one, around solid tiles, by setting its `Velocity`. It needs no code:

```
[ghost]
Position x=20 y=20
Sprite w=6 h=6 color=#e05a5a
Seek target=hero speed=40 stop=8
```

| Field | Meaning | Default |
|---|---|---|
| `target` | the scene id to walk to | empty: stand still |
| `speed` | units a second | 40 |
| `stop` | how near is near enough | 0 |
| `every` | frames between looking for a new way | 15 |

The entity's `Collider` size, or its `Sprite` size without one, decides which gaps it fits through. `stuck` is true while there is no way to the target. `x`, `y` and `tick` hold where it is heading. Many seekers take turns looking for a way, so they don't all do it in the same frame.

When a touch sends the player back to the start, make sure that the seeker isn't waiting there. With `stop=0` it follows, and the player can be sent back forever. Destroy the seeker, move it away too, or ignore touches for a second.

From code, `noir_core::nav::path(world, from, to, size)` returns the points to walk through, or `None` when there is no way, and `nav::clear(world, from, to, size)` says whether a straight line is free. With a size of `[0.0, 0.0]` that is a line of sight. Both look only at the solid tiles of tilemaps. Bodies and sprites don't block a path. In 3D, `Seek` [leads a `Walker`](api-3d.md#finding-a-way-in-3d).

## Attaching entities

`Parent` fixes an entity to another one:

```
[tank]
Position x=100 y=80
Sprite w=16 h=10
[turret]
Parent of=tank y=-6
Sprite w=4 h=10
```

| Field | Meaning | Default |
|---|---|---|
| `of` | the parent's scene id | required |
| `x`, `y`, `z` | the offset from the parent, turning with it | 0 |
| `deg` | in 2D, the child's own turn relative to the parent, in degrees | 0 |
| `yaw`, `pitch`, `roll` | the same in 3D, where the parent has a `Transform` | 0 |
| `turn` | `false` follows without turning, for a health bar or a name | `true` |

The child keeps a normal `Position` (or `Transform`) in world units, set after everything has moved. A place that the scene gives it there does nothing, and `noir check` says so. Only `scale` counts. Move it by changing its `Parent` offset, because a change to its `Position` is overwritten. A child can be a parent too. Despawning a parent despawns its children, and removing the `Parent` component lets a child go. A child with a `Body` should be `kinematic`.
