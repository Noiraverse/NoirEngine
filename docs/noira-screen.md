# Text, mouse and menus

What a player reads and clicks. Part of [Games in Noira](noira.md), which has the language and a whole game.

## Numbers and words on the screen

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
- `\n` starts a new line, in rules and in a scene: `Text text="ARROWS TO MOVE\nSPACE TO JUMP"`. Each line is centered.
- For a text in a corner, use an `Anchor` with a `Margin` instead of a `Position`. The text then stays whole on [screens of any shape](api-2d.md#hud-and-screen-shape), however long it gets.
- For a score alone, `Counter` and `add(score, 10)` do the same with less.

## The mouse and gamepad sticks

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

## Menus

A `Button`, a `Slider` or a `List` in the scene works by itself with the keyboard, the mouse and a gamepad. [The 2D guide](api-2d.md#menus) has their fields. Rules read what the player did, and switch parts of the menu:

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
