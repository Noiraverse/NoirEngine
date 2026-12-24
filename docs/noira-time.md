# Time

Timers, tweens, pause and slow motion. Part of [Games in Noira](noira.md), which has the language and a whole game.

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

- It works on everything that the engine moves: velocities, physics, `Timer`, `Tween`, `Animation`, `Emitter` and `Skeleton`. Music, sounds and buttons go on.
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
