# Games in Noira

This page is enough for a small game. Everything else is in parts, so [read only what you need](#where-the-rest-is).

A game is a folder with two text files. `main.scene` says what is there, and `main.na` holds the rules, in the small language [Noira](https://github.com/Noiraverse/Noira). `noir` does the rest.

```sh
noir new mygame              # a folder with both files
noir check mygame            # lists every mistake, with its place
noir run --scene mygame      # plays it; saving a file starts it again with the change
```

`noir` has Noira's compiler inside, so there is nothing else to install.

## A whole game

Catch the coins with A and D or the arrow keys. `main.scene`:

```text
noir-scene 1
gravity 0 0
bind left A Left
bind right D Right
bind fire Space Enter
[player]
Position x=160 y=168
Velocity
Sprite w=40 h=6 color=#7fd1ae
Clamp min_x=20 max_x=300
[score]
Position x=40 y=10
Text text="SCORE 0"
Counter label="SCORE "
[lives]
Position x=280 y=10
Text text="LIVES 3"
Counter value=3 label="LIVES "
[banner]
Position x=160 y=80
Text text="" size=2
[again]
Position x=160 y=110
Text text=""
Again text="PRESS SPACE"
```

`main.na`:

```
component Coin

on tick
  if over()
    if play_again()
      clear(all Coin)
      set(score, 0)
      set(lives, 3)
      show(banner, "")
    return

  player.vx = 0
  if held("left")
    player.vx = -180
  if held("right")
    player.vx = 180

  if every(45)
    spawn
      Position x=random(20, 300) y=-5
      Velocity y=70
      Sprite w=8 h=8 color=#f2d16b
      Coin

  for coin in all Coin
    if overlap(coin, player)
      add(score, 1)
      play("coin", 0.4)
      destroy(coin)
      continue
    if coin.y > 185
      destroy(coin)
      if add(lives, -1) == 0
        stop(banner, "GAME OVER")
```

## The scene

- Settings come first: `view 320 180` is the visible area and its default, `clear #101018` the background, `gravity 0 0` turns gravity off for 2D bodies, and `bind jump Space W PadA` gives keys to an action.
- `[player]` starts a thing with that id, made of a-z, 0-9 and `_`. Each line under it is a component with its fields. What you leave out has its default.
- x goes right and y goes **down**. 0, 0 is the top left, and `Position` is the middle of a thing. Speeds are in units per second.
- `#` starts a comment on a line of its own only. A text with spaces needs quotes.
- Files are named from the game's folder: `Image file=images/ship.png` beside a `Sprite` draws a picture. `sounds/laser.wav` is the sound `laser`. `blip`, `hit`, `coin`, `jump`, `explosion` and `tone` are built in.
- The built-in letters are all capitals. A character is 6 units wide at `size=1`.
- For physics, a thing needs `Position`, `Body` and `Collider`. `Body kind=fixed` is a wall, `kind=kinematic` moves by its `Velocity` only, and a plain `Body` falls and is pushed. `Collider w=8 h=8` is a box, and `Collider shape=ball r=4` a ball.

## When rules run

- `on start` runs once, `on tick` every frame before motion and physics, 60 times a second, and `on late` after physics.
- Rules can read and change any engine component. Fields have the names they have in a scene file, such as `crate.Body.kind = "fixed"`. `x y`, `vx vy` and `w h` belong to `Position`, `Velocity` and `Sprite`. For those fields of other components, write the component too, as in `crate.Transform.x`.
- `component Enemy hp=3` declares a component of the game's own. The scene can then use it, and saves and replays include it.
- There are no global variables. Everything that a game remembers is in components, where saves and replays find it. Put `component Game wave=1` on a thing such as `[game]`.

## Lines and names

- Blocks are indented by two spaces. `# ` starts a comment, and `#4cb05a` is a color.
- `component Enemy speed=30 target:Enemy` declares data. A field's starting value gives its type: number, true or false, text or color. A number keeps about seven digits, so `coins += 1` does nothing anymore once there are 16,777,216. For more, write `coins:whole=0`. It holds a whole number from -2,147,483,648 to 2,147,483,647, which counts exactly and stops at those limits. A `Counter` counts exactly even further. `target:Enemy` refers to another thing that has an `Enemy`. Component names start with a capital letter and all other names with a small one.
- `thing.speed` reads a field. If two components of a thing have a field with the same name, write `thing.Enemy.hp`. Things in the scene can be used by their id, like `player` above.
- `let` makes a name and `=` changes it. `+=`, `-=`, `*=`, `/=` and `//=` work something out with the old value.
- `if`, `else if` and `else` choose, with `==`, `!=`, `<`, `<=`, `>`, `>=`, `and`, `or` and `not`. Numbers have `+`, `-`, `*`, `/`, `//` and `%`.
- `7 / 2` is 3.5. `7 // 2` is 3, because `//` rounds down to a whole number, and `7 % 2` is the 1 that is left over. Below zero they round down too: `-7 // 2` is -4 and `-7 % 2` is 1. So `x % 320` is always from 0 up to 320, also for something that left the screen on the left.
- `fn half(x)` is a function of your own, and `return` ends it. It can say its types too, as in `fn half(x: number) -> number`, and then it can also use `int`, a whole number with 64 bits. There, `/` always gives a `number` and `//` is only for `int`. Your own functions win over the ones below with the same name.
- `"GAME OVER"` is a text. `f"WAVE {n} OF {last}"` puts values into one: numbers, other texts, true and false. `+` joins two texts, and `text(n)` makes one of a number. In quotes, `\"` is a quote, `\n` starts a new line and `\\` is a `\`.
- `[1, 2, 3]` is a list, and `list[0]` is its first item.

## Loops

- `for enemy in all Enemy` visits every enemy. `near shot within 8` after it visits only the close ones, and `touching shot` those whose box touches the shot's. The box is the engine's `Collider`, or without one the `Sprite`, and it doesn't turn with the thing.
- `for i in 0..4` counts from 0 to 3, and `for item in list` visits what is in a list.
- `break` ends a loop, and `continue` goes on with the next round.

There is no `while` in a game and a function can't call itself, so every frame finishes.

## Making and removing things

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

## Functions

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
| `nearest(all Enemy, hero)`, `nearest(all Enemy, hero, 80)` | The one that is closest to a thing, in 2D and 3D, or nothing. With a number, only what is within that distance counts. The thing itself never does. Ask before you use it: `let enemy = nearest(all Enemy, hero)` and then `if enemy` |
| `overlap(a, b)` | Whether the boxes of two things touch |
| `touches(a, b)` | Whether two things with a `Body` touch, in 2D and 3D. [More about it](noira-touch.md#what-touches-what) |
| `tile(map, x, y)`, `set_tile(map, x, y, "#")` | The letter that a `Tilemap` has at a place, and another one for it. [More about tiles](noira-grids.md) |
| `touches_tile(hero, map, "^v")` | Whether the box of a thing touches a tile with one of these letters |
| `cell(board, col, row)`, `set_cell(board, col, row, n)`, `fill(board, n)`, `shuffle(board)` | The numbers in a `Board`. [More about boards](noira-grids.md#boards) |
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
| `quit()`, `change_key("jump")`, `usual_keys()` | Ends the game, makes the next key that the player presses the one for `jump`, and gives all actions their keys back. [More about the window, keys and the mouse](noira-screen.md#the-window-and-its-keys) |
| `play("coin", 0.4)` | Plays a sound at that volume. `play("hit", 0.4, random(0.9, 1.1))` also gives it a pitch, so that no two hits sound the same: 1 is as recorded, 2 twice as fast and high, and 0.5 half |

`pi` is a number, and `dt` is how long a frame takes, 1/60 of a second. `match` and `while` can't be names, because they may get a meaning later.

## Where the rest is

| To do this | Read |
|---|---|
| Walls, tilemaps, moving platforms, what touches what, what is in the way, who sees whom | [Walls and touches](noira-touch.md) |
| Dig, build and ask for tiles, coins and enemies from a map, maps from Tiled, boards, cards, lists that change | [Tiles and boards](noira-grids.md) |
| Text with numbers, longer texts, typing, lines and rings, the mouse and sticks, menus, full screen | [Text, typing, mouse and menus](noira-screen.md) |
| Timers, animations, things that move by themselves, pause, slow motion, short breaks | [Time](noira-time.md) |
| Levels, saved scores, enemies from a file, music and volume | [Levels, saves and music](noira-levels.md) |
| Prove that a game can be won, more than one file, export, older games | [Test and export](noira-check.md) |
| Camera, lights and shadows, particles, corners of the screen, finding a way | [2D](api-2d.md) |
| A game in 3D | [3D](api-3d.md), and its part about [touches](noira-touch.md#what-touches-what-in-3d) |
| Touch screens, two players, keys that players can change | [Input](api-input.md) |
| Every field of a basic component, balls and paddles, the `noir` commands | [The API guide](api.md) |

A search for a component's name in `docs/` finds its fields. `examples/` has 41 small games and scenes.
