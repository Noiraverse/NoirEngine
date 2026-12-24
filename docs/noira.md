# Games in Noira

[Noira](https://github.com/Noiraverse/Noira) is a small language for game rules. Put a `main.na` next to a game's `main.scene`, and `noir run` plays by it. There is no Rust code to write and nothing to compile:

```sh
noir run --scene examples/flappy
```

All eleven sample games are in `examples/`, from `examples/pong` to the 3D shooter `examples/arena`. The Rust version of each is in `games/`. Ten of them match the recording of the Rust version, hash for hash. Ring (`arena`) has its own recording, because `hypot` in Noira can differ from the engine's in the last digit.

`noir new mygame --noira` makes a folder with both files to start from, and `noir run --scene mygame` plays it.

The first time you run a game in Noira, `noir` downloads Noira's compiler, about 2 MB. After that you don't need the internet. It keeps the compiler where [Noi](https://github.com/Noiraverse/Noi), Noira's package manager, keeps its own: in `%LOCALAPPDATA%\noi` on Windows. If you use both, each version is downloaded once. On other systems, which are paused, there is nothing to download: set the environment variable `NOIRA_COMPILER` to the path of a Noira that you built.

If the game's folder has a `noi.txt`, its line `noira VERSION` has to name the Noira that your NoirEngine uses. If it names another one, `noir` says which two they are and stops.

Noira is young and its syntax will change, so a game may need edits after an update. [`noir fix`](#games-from-before-00224) makes the ones that 0.0.224 needs. [The whole language](#the-whole-language) for games is further down.

## What it looks like

The scene says what is there:

```text
noir-scene 1
[player]
Position x=160 y=90
Velocity
Sprite w=8 h=8 color=#7fd1ae
Move
[enemy]
Position x=20 y=20
Velocity
Sprite w=8 h=8 color=#ff6060
```

`main.na` says what happens:

```
on tick
  let dx = player.x - enemy.x
  let dy = player.y - enemy.y
  let far = hypot(dx, dy)
  if far > 4
    enemy.vx = dx / far * 30
    enemy.vy = dy / far * 30
```

- `on start` runs once, `on tick` every frame before motion and physics, and `on late` after physics.
- Rules can read and change any engine component. Fields have the names they have in a scene file, such as `crate.Body.kind = "fixed"`. `x y`, `vx vy` and `w h` belong to `Position`, `Velocity` and `Sprite`. For those fields of other components, write the component too, as in `crate.Transform.x`.
- `component Enemy hp=3` declares a component of the game's own. The scene can then use it, and saves, replays and `query` include it.
- To play without gravity, put `gravity 0 0` above the first `[id]` in the scene.

## The whole language

### Lines and names

- Blocks are indented by two spaces. `# ` starts a comment, and `#4cb05a` is a color.
- `component Enemy speed=30 target:Enemy` declares data. A field's starting value gives its type: number, true or false, text or color. A number keeps about seven digits, so `coins += 1` does nothing anymore once there are 16,777,216. For more, write `coins:whole=0`. It holds a whole number from -2,147,483,648 to 2,147,483,647, which counts exactly and stops at those limits. A `Counter` counts exactly even further. `target:Enemy` refers to another thing that has an `Enemy`. Component names start with a capital letter and all other names with a small one.
- `thing.speed` reads a field. If two components of a thing have a field with the same name, write `thing.Enemy.hp`. Things in the scene can be used by their id, like `player` above.
- `let` makes a name and `=` changes it. `+=`, `-=`, `*=`, `/=` and `//=` work something out with the old value.
- `if`, `else if` and `else` choose, with `==`, `!=`, `<`, `<=`, `>`, `>=`, `and`, `or` and `not`. Numbers have `+`, `-`, `*`, `/`, `//` and `%`.
- `7 / 2` is 3.5. `7 // 2` is 3, because `//` rounds down to a whole number, and `7 % 2` is the 1 that is left over. Below zero they round down too: `-7 // 2` is -4 and `-7 % 2` is 1. So `x % 320` is always from 0 up to 320, also for something that left the screen on the left.
- `fn half(x)` is a function of your own, and `return` ends it. It can say its types too, as in `fn half(x: number) -> number`, and then it can also use `int`, a whole number with 64 bits. There, `/` always gives a `number` and `//` is only for `int`. Your own functions win over the ones below with the same name.
- `"GAME OVER"` is a text. `f"WAVE {n} OF {last}"` puts values into one: numbers, other texts, true and false. `+` joins two texts, and `text(n)` makes one of a number. In quotes, `\"` is a quote, `\n` starts a new line and `\\` is a `\`.
- `[1, 2, 3]` is a list, and `list[0]` is its first item.

### Loops

- `for enemy in all Enemy` visits every enemy. `near shot within 8` after it visits only the close ones, and `touching shot` those whose box touches the shot's. The box is the engine's `Collider`, or without one the `Sprite`, and it doesn't turn with the thing.
- `for i in 0..4` counts from 0 to 3, and `for item in list` visits what is in a list.
- `break` ends a loop, and `continue` goes on with the next round.

There is no `while` in a game and a function can't call itself, so every frame finishes. There are no global variables either. Everything that a game remembers is in components, where saves and replays find it.

### Making and removing things

- `spawn` makes a new thing from the components in the lines under it. A loop that is already running doesn't visit it.
- To do something with the new thing, write `let rocket = spawn` and use `rocket` below the block. To keep it for later frames, store it in a field that refers to a thing: `player.pet = rocket`.
- Such a field is empty at first, and what it refers to can be destroyed. So ask `if enemy.target` before you use `enemy.target.x`. `noir check` lists the lines where you didn't.
- The same goes for what your rules destroy. Don't use a thing after `destroy` in the same round of a loop: leave the round with `continue`, or put the `destroy` last. Otherwise the game stops with a message such as ``this `Shot` was destroyed in line 41``.

```
spawn
  Position x=ship.x y=ship.y - 6
  Velocity y=-260
  Sprite w=2 h=6 color=#ffffff
  Shot
```

### Functions

| Function | What it does |
|---|---|
| `abs(n)` | `n` without its minus sign |
| `sign(n)` | -1, 0 or 1 |
| `min(a, b)`, `max(a, b)` | The smaller or the larger one |
| `clamp(n, low, high)` | `n`, but not below `low` or above `high` |
| `floor(n)`, `round(n)` | The whole number below, or the nearest one |
| `sqrt(n)` | The square root |
| `hypot(x, y)` | How long the way `x`, `y` is |
| `lerp(a, b, t)` | From `a` at `t` 0 to `b` at `t` 1 |
| `sin(n)`, `cos(n)`, `atan2(y, x)` | Angles are in radians |
| `distance(a, b)` | How far apart two things are |
| `overlap(a, b)` | Whether the boxes of two things touch |
| `touches(a, b)` | Whether two things with a `Body` touch, in 2D and 3D. [More about it](#what-touches-what) |
| `random(low, high)` | A number from `low` up to but not including `high`. The same run always gets the same ones |
| `pick(list)` | One item by chance, as in `pick(all Enemy)` |
| `every(n)` | True once every `n` frames |
| `frame()` | How many frames have been played |
| `count(all Enemy)` | How many there are |
| `destroy(thing)` | Removes it |
| `clear(all Enemy)` | Removes all of them |
| `length(list)` | How many items a list has |
| `text(n)`, `text(n, 1)` | Makes a text of a number, with up to two digits after the dot or with exactly as many as you say |
| `int(n)`, `number(n)` | Turns a number into an `int` or `whole` without the part after the dot, and back |
| `held("left")` | Whether the player holds this action |
| `pressed("fire")` | Whether the player pressed it in this frame |
| `add(score, n)`, `set(score, n)` | Changes the `Counter` of a thing and its text, and gives the new value. The text has up to two digits after the dot |
| `show(banner, "READY")` | Changes the `Text` of a thing |
| `stop(banner, "GAME OVER")` | The game is over: shows that text and stops everything that moves. Things with a `Body`, a `Walker` and each `Timer` then stand still until `play_again()` is true or another level starts, and `Touches.thing` is empty. A `Timer` whose thing has an `Always` goes on |
| `over()` | True from `stop` until `play_again()` is true or another level starts |
| `play_again()` | Ask it in every frame after the end, as in `if over() and play_again()`. True once the player wants another round, which needs a thing with `Again` |
| `play("coin", 0.4)` | Plays a sound at that volume. `play("hit", 0.4, random(0.9, 1.1))` also gives it a pitch, so that no two hits sound the same: 1 is as recorded, 2 twice as fast and high, and 0.5 half |

`pi` is a number, and `dt` is how long a frame takes, 1/60 of a second. `match` and `while` can't be names, because they may get a meaning later.

## What the engine does for you

These parts work from the scene, with little or no code. The guides for [2D](api-2d.md), [3D](api-3d.md), [input](api-input.md) and [the rest](api.md) list all of them.

### Standing on a tilemap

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

### Numbers and words on the screen

`show` changes the `Text` of a thing, and `f"..."` puts numbers into it:

```text
[clock]
Position x=280 y=8
Text text=""
[ammo]
Position x=280 y=20
Text text=""
[gun]
Gun
```

```
component Gun shots=3 most=10

fn two_digits(n)
  if n < 10
    return f"0{n}"
  return text(n)

on tick
  let seconds = frame() // 60
  show(clock, f"{seconds // 60}:{two_digits(seconds % 60)}")
  show(ammo, f"{gun.shots} / {gun.most}")
```

- A number shows up to two digits after the dot and no zeros at its end: 2.5, or 3. For a number that shouldn't jump about, `{text(n, 1)}` always shows one: 2.5, or 3.0.
- `{{` and `}}` are plain braces.
- For a text in a corner, use an `Anchor` with a `Margin` instead of a `Position`. The text then stays whole on [screens of any shape](api-2d.md#hud-and-screen-shape), however long it gets.
- For a score alone, `Counter` and `add(score, 10)` do the same with less.

### The mouse and gamepad sticks

`Pointer` on any thing says where the mouse is, and `Sticks` how far each stick of a gamepad is pushed, from -1 to 1:

```
on tick
  ship.vx = ship.Sticks.left_x * 90
  if pressed("shoot")
    spawn
      Position x=ship.Pointer.x y=ship.Pointer.y
      Sprite w=4 h=4 color=#ffffff
  for card in all Card
    if card.Pointer.over and pressed("shoot")
      destroy(card)
```

- `over` is true while the mouse is on the thing's own `Sprite`. So each card needs a `Pointer` of its own.
- `seen` is false until the mouse has moved once. Until then `x` and `y` are 0.
- For clicks, bind the button in the scene: `bind shoot MouseLeft PadRB`.

`examples/aim` uses all of it.

### Menus

A `Button`, a `Slider` or a `List` in the scene works by itself with the keyboard, the mouse and a gamepad. [Menus](api-2d.md#menus) has their fields. Rules read what the player did, and switch parts of the menu:

```
on tick
  if erase.pressed
    sure.hidden = false
    sure.focus = true
  if sure.pressed
    best.Counter.value = 0
    sure.hidden = true
  resume.off = best.Counter.value == 0
```

- `pressed` is true for one frame. `clicks` counts every press.
- `off=true` draws a widget darker, and nothing presses it. `hidden=true` takes it away until you set it back. Both work in the scene, too.
- `focus = true` gives the focus to a widget. When the one with the focus is turned off or hidden, the next one gets it.
- Words of the language, such as `continue`, can't be an id that rules use. So a button that says CONTINUE needs another id.

### Timers, and things that move by themselves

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

### Pause and slow motion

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

### Best scores and saved progress

`Saved` keeps a thing's own components from one run of the game to the next:

```text
[best]
Position x=280 y=12
Text text="BEST 0"
Counter label="BEST "
Saved
[score]
Position x=160 y=12
Text text="SCORE 0"
Counter label="SCORE "
[progress]
Progress
Saved
```

```
component Progress level=1 coins=0

on tick
  if pressed("coin")
    progress.coins += 1
    add(score, 10)
  if score.Counter.value > best.Counter.value
    set(best, score.Counter.value)
```

- It keeps every field of the components that you declared, the number in a `Counter`, and `Volumes`. Everything else, such as `Position`, starts as the scene says. A field that refers to a thing isn't kept.
- What was saved is there right from the start, also in `on start`. In a level that comes later, it's there from the first `on tick`. There's nothing to call: each change is saved by itself.
- To start afresh, set the fields back in your rules.
- The thing needs an id, such as `[best]`, because that's how it's found again.
- In a window it's kept in `saved.txt` beside `main.scene`, in a browser in its storage, under the folder of the page and the title of the window. When you change either, players start fresh. Delete the file to forget everything. When the file is damaged, the game starts fresh and keeps it as `saved.damaged.txt`. An export doesn't include it.
- `noir run --headless` starts afresh each time, so that it always gives the same results. To test saving, add `--saved test.txt` and run it twice.
- A recording has what was saved in it, so `--saved` doesn't go with `--replay`. To test how a game starts with a best score of 40, write the line `saved best Counter value=40` into the recording, below `checkpoint_every`.

`examples/climb` keeps the best score.

### Levels

Each level is a scene file, such as `levels/two.scene`. One thing in `main.scene` gets `Levels` and `Keep`:

```text
[game]
Levels
Keep
```

Rules set `next` to go somewhere else at the end of the frame:

```
on tick
  if count(all Coin) == 0
    game.Levels.next = "levels/two.scene"
  if pressed("again")
    game.Levels.next = game.Levels.now
```

- Everything goes away with its level, except what has a `Keep`, such as the score. If the new level has something with the same id, the one with `Keep` stays.
- `now` is the level that is being played, and starts as `main.scene`. Setting `next` to it starts the level again.
- `began` is true in the first frame of each level. `on start` runs only once in the whole game.
- Rules know things by the ids in `main.scene`. If they use `hero`, each level needs a `[hero]`, unless the hero has a `Keep`. Reach everything else with a loop, such as `for enemy in all Enemy`.
- With a `Fade` beside `Levels`, the screen goes dark before the next level and comes back in it. `Fade seconds=0.4 color=#000000` are its fields, and each half takes that long. The old level stands still meanwhile, and rules wait too. `frame()` goes on counting, so use a `Timer` and not `if frame() == 300` for what has to happen in a level. A scene with `dark=1` begins with a fade.
- Each level has its own `clear`, `view` and `gravity` line. Without one it gets the usual value and not the one of `main.scene`. Keys and the window are those of `main.scene`.
- Name levels from the folder of `main.scene`. A level's own images and tilemaps are looked up from the level's folder.

### Things from a file

Describe an enemy once, in a scene file of its own, and use it anywhere with `Prefab`. In rules:

```
let enemy = spawn
  Position x=200 y=40
  Prefab file="slime.scene"
```

and in a scene or level:

```text
[slime1]
Position x=120 y=163
Prefab file=slime.scene
```

- It gets all components of the first thing in the file, except those that it has already. So `Position` says where it goes, and a `Slime hp=20` beside it replaces the whole `Slime` of the file.
- Other things in the file come along. With `Parent of=slime`, they stay attached to it.
- The file's components are there right after the rules that spawned it. To change them in the spawn itself, write the component there.

`noir check` reads the levels and files that the rules name, and says what is wrong in them. It finds names such as `f"levels/{n}.scene"` too. `examples/coins` has two levels made of such files.

### Music and volume

`play("coin", 0.4)` plays a sound once. Music is a component that says what plays now, over and over:

```text
[game]
Music sound=day volume=0.5
Volumes
Keep
```

```
on tick
  if game.Levels.began
    game.Music.sound = "night"
  if hero.x > 300
    game.Music.sound = ""
  if pressed("mute")
    game.Volumes.all = 1 - game.Volumes.all
```

- `day` is `sounds/day.ogg` or `sounds/day.wav` beside `main.scene`.
- When `sound` changes, the old track fades out while the new one fades in. An empty one ends the music. Setting the track that already plays changes nothing.
- `fade` is how many seconds that takes, 1 if you leave it out. A new `volume` is reached at the same speed. With `fade=0`, both happen at once.
- `Volumes` has `all`, `music` and `sounds`, each from 0 to 1, for a settings menu.
- With `Keep`, the music goes on through a change of level.

### What touches what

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
- `thing` holds just one, so put `Touches` on each coin or enemy and not only on the hero. Or ask about two things with `touches(hero, coin)`. That needs no `Touches`, only a `Body` and a `Collider` on both.
- A coin has a `Body kind=fixed` and `sensor=true` in its `Collider`, so nothing bumps into it.
- `on tick` sees what the frame before ended with, and `on late` sees this frame.

`examples/coins` is a small game with all of this. For things without a `Body`, there are `overlap` and `distance`.

### What touches what in 3D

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

`examples/shards` is a small game with this, and `examples/lantern` a bigger one: a dark cellar with a menu, two levels, lamps with shadows and a saved best.

### What passes through what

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

## Check without playing

```sh
noir check examples/flappy
```

This lists all mistakes in a game's rules and scene, each with its place, or says `ok`. It also finds names that nothing answers to, such as `pressed("jmp")` without a `bind jmp` in the scene, or a sound that isn't there. `noir run` plays such a game anyway and writes a `warning` for each. Without a folder, it checks the game in the current one. The exit code is 0 when everything is fine and 2 when not.

`noir check --speed` also says how each loop over things runs. A loop that takes eight things at a time is much faster with thousands of them. When one can't, it names the line in the way.

## Check by playing

A game can come with recordings that prove it can be won. Record one while you play, and say what has to be true at the end:

```sh
noir run --scene mygame --record mygame/tests/win.replay --goal "plate.finished" --goal "score.Counter.value >= 5"
```

After each change, `noir test` plays every recording in the game's folder and its `tests` folder, much faster than you could:

```
$ noir test mygame
mygame/tests/win.replay: failed. The goal `plate.finished` wasn't reached: it is `false`.
0 of 1 passed
```

- A goal is written like a condition in rules: `hero.x > 200`, `banner.text == "WON"` or `count(all Enemy) == 0`. `over()` is true when the game has ended. `plate.finished` alone means that it's true. When two components of the thing have such a field, name the one you mean, as in `score.Counter.value`.
- Each goal is a line in the recording, such as `goal plate.finished`, so you can also add or change it there.
- Only the goals count when a recording has some. A small change to the game often makes it play a bit differently from then on, and `noir test` just mentions that. Without a goal, everything has to be the same as when it was recorded.
- `noir run --headless --scene mygame --replay mygame/tests/win.replay` checks both, and adds the options for screenshots and `--dump` when you want to see why.
- `noir run --headless --scene mygame --debug --frames 60 --screenshot 60:shot.png` saves a picture with an outline around everything that can be touched, and its name. In a window, F3 shows the same and how long each part of a step takes. [The guide](guide.md#the-debug-view) says what the colors mean.
- You can write a recording by hand, too. `input 30 jump` presses `jump` in frame 30, and `input 40 jump:up` lets go.
- `click 5 play` presses the button of a menu that has the id `play`, wherever it is.
- `wait count(all Enemy) == 0` waits until something is true, and is written like a goal. The frames of the lines after it count from that moment. So the recording still fits when the game gets a bit slower or faster. `frames` is the most that the game may take:

```text
noir-replay 1
seed 1
frames 3000
click 5 play
wait count(all Enemy) == 0
click 30 next
wait banner.text == "LEVEL 2"
goal lives.Counter.value == 3
```

The exit code of `noir test` is 0 when all pass, 1 when one fails and 2 when there are none.

`examples/shards/tests/win.replay` picks up all five shards and ends on the plate. An export leaves recordings and the `tests` folder out.

## More than one file

`use hud` on a line of its own adds `hud.na` from the same folder. You can call its functions with or without the file's name in front: `hud.show(5)` and `show(5)` mean the same. `use patrol` also finds `libraries/patrol.na`, where Noi puts the libraries that a game uses. A library's functions have its name in front, as in `patrol.turn(guard)`.

`use noirengine` names the framework for games: `on tick`, `spawn`, `near` and everything else on this page that isn't part of Noira itself. Every game has it, so you can leave the line out for now. It doesn't look for a file, so don't call one of yours `noirengine.na`.

Only `main.na` can have `on start`, `on tick` and `on late`.

A library made for programs also works in a game if it only has functions that say their types. Some things are only for programs so far, such as `record`, `enum` and `const`. And `all`, `component`, `on`, `spawn` and `within` are words of games, so a game can't use a library that has a function or a variable with one of those names. The message says which one it is.

## Games from before 0.0.224

NoirEngine 0.0.224 moved to a newer Noira, and games changed with it:

- The first line, `noira 1` or `noira 2`, is gone.
- In a function that works with `int`, `/` dropped the part after the dot. That is `//` now.
- `%` rounds down below zero, so `-7 % 3` is 2. It gave -1 before.
- Files with rules end in `.na`. `main.noi` and `main.noira` don't work any more.

`noir fix` changes the first two in the game's files, renames the files and lists each line it changed:

```sh
noir fix mygame
```

It can't know what you want below zero, so it lists the lines with a `%` or `//` whose left side could get there. Look at those yourself. If the rules have a mistake, it says so and changes nothing. It also changes libraries that only work in games, because they have a `component` or a function that doesn't say its types. Other libraries stay as they are: get a newer version of each, or run `noira fix` on its file.

## While you edit

Save any of the files and the running game picks it up. What play has changed stays, such as a score or a position. What is still at its starting value follows the file, so a new `speed=60` works at once.

If a file has a mistake, the game goes on with the version it had, and the log says where the mistake is and often how to fix it:

```text
main.na:15:21: `bird` has no field `impulze`. Did you mean `impulse`?
```

Some mistakes only show during play, such as an index past the end of a list. The rules undo what they did in that event, and the game stops with the message on screen until you save a fix. Without a window, `noir run` ends with exit code 2.

A run whose files changed can't be recorded, because no replay could play it again from the start.

## Exporting

`noir export` makes a game that others can play, for desktop, web and Android:

```sh
noir export examples/flappy --out flappy-dist
```

For desktop, this takes less than a second and needs no Rust: the game is a copy of `noir` with your scene, your files and the finished rules in `main.rules` next to it. It only plays that game, and has none of the other commands. Keep them together. With a `noir` from a release, a web export needs no Rust either. It downloads the player for web pages once, about 15 MB, and puts the rules in `main.rules` and the game's other files in `main.files` beside the page. Android exports and games with Rust code need Rust and NoirEngine's source, and so does a web export with a `noir` that you built yourself.

Exported rules play exactly like in `noir run`, frame for frame. Both use the same machine code.

[A benchmark](../bench/noira/README.md) plays the same games in Noira and in Rust. Exported Noira rules are 1.7 to 3 times faster than ordinary Rust there, and slower than Rust tuned by hand. [Another one](../bench/languages/README.md) compares Noira with C, C++, Zig and more, without an engine.

Two things differ from `noir run`:

- After a mistake that only shows during play, what the rules changed earlier in that event stays changed.
- A game can also have Rust code in `src/main.rs`. Its scene and rules can't use components which that code adds. Declare them in `main.na` instead, and the Rust code can still read them.

## What doesn't work yet

- `noir` plays games only. A Noira file with `fn main()` is a program, which `noira build` makes.

- A level in a folder can't use images or tilemaps from outside of that folder.
