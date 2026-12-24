# Walls and touches

What holds, what touches and what passes through. Part of [Games in Noira](noira.md), which has the language and a whole game.

## Standing on a tilemap

Give the map `Body kind=fixed`, and everything with a `Body` and a `Collider` lands on its `solid` tiles:

```text
bind left A Left
bind right D Right
[level]
Position
Tilemap file=levels/one.txt tile=8 legend="##5b6ea8" solid="#"
Body kind=fixed
[hero]
Position x=40 y=10
Velocity
Body fixed_rotation=true
Collider w=6 h=8 friction=0
Sprite w=6 h=8 color=#7fd1ae
```

```
on tick
  hero.vx = 0
  if held("left")
    hero.vx = -60
  if held("right")
    hero.vx = 60
```

`friction=0` keeps the hero from sticking to walls. Of two things that touch, the lower `friction` and the higher `restitution` count. So a ball with `restitution=1` bounces off any wall at full speed, and the wall needs nothing. `fixed_rotation=true` keeps it upright.

A hero with `fixed_rotation=true` also rides on a moving platform, whatever its `friction` is. The platform is a `Body kind=kinematic` that moves by its `Velocity` or a `Tween`. While the hero stands on it, `hero.vx` is the speed on the platform, so the rules above work there as on the ground. In the air it's the speed in the world: a jump takes the platform's speed along, and a rule that sets `hero.vx = 0` there takes it away again, so the hero comes down further back. To keep it, change `vx` in the air only when a key is held. A platform with `friction=0` is ice and carries nobody. A thing that can turn, such as a crate, is only held by its friction, so with `friction=0` the platform slides away under it.

## What touches what

Give a thing with a `Body` and a `Collider` the component `Touches`, and rules can ask what it touches:

```
component Coin

on tick
  if pressed("jump") and hero.Touches.below
    hero.vy = -250
  for coin in all Coin
    if coin.Touches.thing == hero
      add(score, 1)
      destroy(coin)
```

- `below`, `above`, `left` and `right` say whether something solid is on that side.
- `thing` is what it touches, and empty when that is nothing. To use its fields, ask first: `if coin.Touches.thing`.
- `started` and `ended` are true in the one frame where a touch begins or ends, and `count` is how many things it touches.
- `hit` is how fast the two came together, in units a second, in the frame where they meet, and 0 in all others. It also counts when a hero at the wall of a map falls onto its floor, although `started` is false then. So a long fall can cost a life, and a hard landing can be louder:

```
on tick
  if hero.Touches.hit > 400
    add(lives, -1)
```

- `thing` holds just one, so put `Touches` on each coin or enemy and not only on the hero. Or ask about two things with `touches(hero, coin)`. That needs no `Touches`, only a `Body` and a `Collider` on both.
- A coin has a `Body kind=fixed` and `sensor=true` in its `Collider`, so nothing bumps into it.
- `on tick` sees what the frame before ended with, and `on late` sees this frame.

### Jumping on an enemy

An enemy that is hit from above goes away, and from the side it takes a life. The hero has a `Hero` in the scene:

```
component Slime
component Hero safe=0

on tick
  if hero.safe > 0
    hero.safe -= 1
  for slime in all Slime
    if touches(slime, hero)
      if hero.y < slime.y - 7
        hero.vy = -200
        destroy(slime)
      else if hero.safe == 0
        hero.safe = 60
        add(lives, -1)
```

Compare the places and not the speed. The landing has already stopped the fall when `touches` is true, so `hero.vy > 0` is false then. How hard it was is in `hero.Touches.hit`. `safe` gives the hero a second to get away, or each frame of the touch would take a life. A hero that is 12 high and stands on a slime that is 8 high is 10 units above it, so the 7 leaves some room. In 3D, up is a larger `y`: `hero.Transform.y > slime.Transform.y + 0.5`.

`examples/coins` is a small game with all of this. For things without a `Body`, there are `overlap` and `distance`.

## What is in the way

A `Ray` is a straight line from its thing to the point `x`, `y` away, and it ends at the first thing with a `Body` and a `Collider`. `Sight` says whether a thing sees another one:

```text
[laser]
Position x=20 y=20
Ray x=0 y=150
Line w=2 color=#ff4a5e
[guard]
Position x=150 y=60
Sprite w=9 h=9 color=#e8705a
Sight target=hero range=90 angle=80 facing=90
[hero]
Position x=60 y=60
Body fixed_rotation=true
Collider w=8 h=8
Sprite w=8 h=8 color=#7fd1ae
[banner]
Position x=160 y=20
Text text=""
```

```
on tick
  laser.Line.y = laser.Ray.distance
  if laser.Ray.thing == hero
    stop(banner, "THE LASER GOT YOU")
  if guard.sees
    stop(banner, "THE GUARD SAW YOU")
```

- `Ray.thing` is what the line meets, and empty when that is nothing. `distance` is how far it gets, and `end_x`, `end_y` and `end_z` are where it ends.
- `Sight` has the id of a thing in `target`. `sees` is true when that is at most `range` away, inside a cone of `angle` degrees, and nothing solid is in between. `distance` is how far away it is, seen or not.
- The cone points along the thing plus `facing` degrees. At 0 that is to the right, at 90 down, at 180 left and at 270 up. Leave `angle` out for eyes on all sides.
- Both turn with their thing. In 3D, `Ray z=-20` looks ahead, and so does a `Sight` with `facing=0`.
- Sensors aren't in the way, nor is what the two `Group`s let through. A `Ray` stops at a tilemap with a `Body`, and `Sight` at any solid tile.
- `on tick` sees what the frame before ended with, as with `Touches`.

`examples/sneak` is a small game with both: a crate stops the laser, and a guard walks up and down.

## What touches what in 3D

All of this works the same in 3D, with a `Collider3d` instead of a `Collider`. A pickup is then a sensor that the player walks through, with no distances to work out:

```text
[ground]
Transform y=-0.5
Body kind=fixed
Collider3d w=20 h=1 d=20
[player]
Transform y=1
Body kind=kinematic
Collider3d shape=capsule r=0.3 h=1.8
Walker speed=4 jump=6
[gem1]
Transform x=3 y=1 scale=0.4
Mesh color=#ffd166
Body kind=fixed
Collider3d shape=ball r=0.4 sensor=true
Touches
Gem
```

```
component Gem

on tick
  for gem in all Gem
    if gem.Touches.thing == player
      destroy(gem)
```

`examples/shards` is a small game with this, and `examples/lantern` a bigger one: a dark cellar with a menu, two levels, lamps with shadows and a saved best. `examples/slimes` has the most in it: three levels in 3D with slimes that wake up, find their way to you over ramps and are squashed by a jump, animated models, gates and a run that costs breath.

## What passes through what

`OneWay` makes a platform to jump up through: it holds only what lands on it from above. `Group` lets things of one kind ignore another:

```text
bind down S Down
[ledge]
Position x=110 y=60
Body kind=fixed
Collider w=110 h=6
Sprite w=110 h=6 color=#4a4366
OneWay
Group name=ledge
[hero]
Position x=110 y=40
Velocity
Body fixed_rotation=true
Collider w=8 h=10 friction=0
Sprite w=8 h=10 color=#7fd1ae
Group name=hero
```

```
on tick
  hero.Group.ignores = ""
  if held("down")
    hero.Group.ignores = "ledge"
```

- `ignores` lists the names of groups, as in `Group name=rock ignores="rock coin"`. These rocks pass through each other and through coins. It's enough if one of the two ignores the other. A thing without a `Group` meets everything.
- What is ignored doesn't show up in `Touches` either. `overlap`, `near` and `touching` in rules only look at places, so they ignore no one.
- The rule above lets the hero climb down through the ledge.
- `OneWay` works on a `Tilemap` too. Put the platforms in a map of their own, and the solid ground in another.
- `Group` also works in 3D, and `OneWay` in 2D only.

`examples/climb` has a ledge to jump up through, and rocks that ignore each other.
