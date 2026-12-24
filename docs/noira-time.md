# Time

Timers, tweens, animations, pause and slow motion. Part of [Games in Noira](noira.md), which has the language and a whole game.

## Timers, and things that move by themselves

`Timer` counts seconds. `Tween` moves, turns, grows or fades its thing over some seconds:

```text
[wave]
Timer seconds=3 repeat=true
[lift]
Position x=90 y=140
Velocity
Body kind=kinematic
Collider w=50 h=6
Sprite w=50 h=6 color=#8f86c4
Tween x=60 seconds=2 back=true repeat=true
```

```
component Rock

on tick
  if wave.Timer.done
    spawn
      Position x=random(20, 300) y=0
      Velocity y=60
      Sprite w=8 h=8 color=#c46a4a
      Tween turn=180 fade=0 seconds=2
      Rock
  for rock in all Rock
    if rock.Tween.done
      destroy(rock)
```

- Both start by themselves. With `on=false` they wait until a rule sets `on = true`, as in `door.Tween.on = true`. At the end they turn themselves off, unless `repeat=true`.
- `done` is true in one `on tick`, right after the end. `passed` is how many seconds are over, and `passed = 0` starts again.
- `x` and `y` say how far it moves from where it is when the tween starts, and `turn` how many degrees it turns. `grow=2` makes it twice as large, and `fade=0` lets it disappear.
- `back=true` goes there and back, which takes twice the `seconds`. `reverse=true` ends with how the thing is now. So `Tween x=-200 fade=0 reverse=true` slides and fades it in from the left.
- `ease` is `linear`, `in` (starts slowly), `out` (ends slowly), `in_out`, `overshoot` or `bounce`. It's `in_out` if you leave it out.
- A thing has one `Timer` and one `Tween`. For a second timer, use another thing, such as `[wave]` above. It needs nothing else.
- A platform that carries others needs `Body kind=kinematic` and a `Velocity`. A thing with `Parent` moves and turns relative to its parent.

`examples/climb` has lifts, falling rocks and a title that fades out.

## Animations by name

`Clips` gives the cells of a picture names, and rules say which one plays:

```text
[hero]
Position x=40 y=100
Velocity
Sprite w=16 h=16
Image file=images/hero.png cols=8 rows=2
Clips list="idle=0-1/30 run=2-5/6 jump=6 hit=8-10/5!" play=idle
```

```
on tick
  if hero.Clips.play == "hit" and not hero.Clips.done
    return
  if hero.vx == 0
    hero.Clips.play = "idle"
  else
    hero.Clips.play = "run"
    hero.w = 16 * sign(hero.vx)
```

- `run=2-5/6` shows the cells 2 to 5 for 6 frames each, and again from the start. `!` at the end plays it only once, and it stays on its last cell. Cells count from 0, from left to right and then down.
- A new name in `play` begins at its first cell, and the same name goes on. To begin the same one again, also set `hero.Clips.now = ""`.
- `done` is true once an animation with `!` is over.
- A `Sprite` with a negative `w` is mirrored, so one picture is enough for left and right.
- A 3D model works the same, with the names of its own animations: `Clips play=walk`. The list then has only those that play once, with their seconds, as in `list="attack=0.8!"`. `noir check` names the animations of a model and their seconds when `play` has a wrong name.

## Pause and slow motion

One thing gets a `Time`, and its `speed` says how fast everything goes. 0 is a pause, 0.5 is half as fast:

```text
[game]
Time
[paused]
Position x=160 y=90
Text text="" size=2
Tween y=-6 seconds=0.6 back=true repeat=true
Always
```

```
on tick
  if pressed("pause")
    game.Time.speed = 1 - game.Time.speed
    show(paused, "")
    if game.Time.speed == 0
      show(paused, "PAUSED")
  if game.Time.speed == 0
    return
```

- It works on everything that the engine moves: velocities, physics, `Timer`, `Tween`, `Animation`, `Clips`, `Emitter` and `Skeleton`. Music, sounds and buttons go on.
- Your own rules run in a pause too, so that they can end it. The `return` above skips the rest of `on tick`. Give `on late` the same two lines if you have one.
- For what your rules move themselves in slow motion, use `dt * game.Time.speed` in place of `dt`. `every(n)` and `frame()` count every frame.
- A thing with `Always` goes on at the normal speed, such as a menu that slides in. It doesn't work for a thing with a `Body`.
- `speed` can be up to 4.

`examples/climb` pauses with P.

For a short break, such as a second between two points, use the same `Time` and a `Timer` that goes on. `stop` is for the end of a round, because after it everything waits for the player:

```text
[game]
Time
[rest]
Timer seconds=1 on=false
Always
```

```
on tick
  if rest.Timer.done
    game.Time.speed = 1
    show(banner, "")
  if game.Time.speed > 0 and ball.x > 330
    add(score, 1)
    show(banner, "POINT!")
    ball.x = 160
    game.Time.speed = 0
    rest.Timer.on = true
```
