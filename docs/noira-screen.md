# Text, typing, mouse and menus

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

## Longer texts

A `Paragraph` beside a `Text` breaks its lines, so that none gets wider than `width` units:

```text
[tale]
Position x=160 y=65
Text text="THE GATE IS OPEN. COLD AIR COMES UP FROM BELOW."
Paragraph width=200 speed=40
```

- `align` is `left`, `center` or `right`. The whole block is still around its `Position`.
- With a `speed`, that many letters appear in a second, each where it stays. Without one, all are there at once.
- `done` is true once every letter is there. `tale.shown = 0` begins again, as for a new text, and `tale.shown = 9999` shows everything.

## Lines and rings

`Line` draws from its thing to the point `x`, `y` away, and `Ring` draws a circle around it:

```text
[tower]
Position x=80 y=90
Sprite w=12 h=12 color=#8f86c4
Ring r=60 w=1 color=#ffffff60
Line w=2 color=#ffd166
Tower
[wait]
Ring r=8 w=8 color=#e8705a
Anchor x=1 y=1
Margin
```

```
component Tower wait=0

on tick
  tower.wait = max(tower.wait - 1, 0)
  wait.Ring.part = 1 - tower.wait / 60
  let slime = nearest(all Slime, tower, 60)
  if slime
    tower.Line.x = slime.x - tower.x
    tower.Line.y = slime.y - tower.y
  else
    tower.Line.x = 0
    tower.Line.y = 0
```

- `r` is the outer edge of a ring and `w` how wide its line is. With `w` as large as `r` it's a full disc.
- `part` draws only so much of a ring, from the top and clockwise, such as 0.25 for a quarter. That shows how long something still takes, or how much life is left. An `Angle` turns the start.
- A line without a length isn't drawn. `w` is its width.
- The last two digits of a color say how solid it is: `#ffffff60` lets a lot through.
- They are drawn over the sprites, under texts, and follow a `Layer`. With an `Anchor` they stay on the screen. They are only pictures, so nothing bumps into them.
- In 3D there are none on things in the world, but those with an `Anchor` work.

## Typing

A `Field` is a box that the player types into, such as for a name or a password:

```text
[name]
Position x=160 y=120
Field hint="YOUR NAME" most=12
Saved
```

```
on tick
  if name.entered and name.Field.text != ""
    show(banner, f"HELLO, {name.Field.text}")
    name.hidden = true
```

- `text` is what is in it, and `most` how many characters it takes. `entered` is true for the frame in which the player presses Enter.
- While it has the focus, letters, digits and the space key only write, so W doesn't walk. Set `name.hidden = true` or give the focus to something else when the player is done.
- It takes what the keyboard gives, with accents too. The last letter goes away with Backspace. There is no moving about in the text, and phones have no keyboard for it.
- `Saved` keeps its text for the next time.

`examples/story` uses both, with buttons for what to do next.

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

A `Button`, a `Slider`, a `List` or a [`Field`](#typing) in the scene works by itself with the keyboard, the mouse and a gamepad. [The 2D guide](api-2d.md#menus) has their fields. Rules read what the player did, and switch parts of the menu:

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
- A menu with several pages needs no `hidden`: say which pages each part is on, and let rules open one. While another page is open, the widget, text, sprite, line or ring isn't there. `Pages` goes on one thing, and any other word, such as `play` here, shows none of them:

```text
[game]
Pages now=title
[start]
Position x=160 y=80
Button text=START
Page on=title
[settings]
Position x=160 y=100
Button text=SETTINGS
Page on="title pause"
```

```
on tick
  if start.pressed
    game.Pages.now = "play"
  if settings.pressed
    game.Pages.now = "settings"
```

- To keep a menu on the screen while the camera moves, give its parts an `Anchor` in place of a `Position`.
- `examples/beacon` is a whole game with a title, settings, a pause and an end, in three levels.
- Words of the language, such as `continue`, can't be an id that rules use. So a button that says CONTINUE needs another id.

## The window and its keys

A menu can switch to the full screen, let the player pick another key, and end the game:

```text
bind jump Space
bind menu Escape
[game]
Screen
[full]
Position x=160 y=60
Button text="FULL SCREEN" w=130 h=14
[key]
Position x=160 y=80
Button text="JUMP WITH: <key jump>" w=130 h=14
[leave]
Position x=160 y=100
Button text="QUIT" w=130 h=14
```

```
on tick
  if full.pressed
    game.Screen.full = not game.Screen.full
  if key.pressed
    change_key("jump")
  if leave.pressed
    quit()
```

- `<key jump>` in a `Text` or a `Button` shows the key that the player has for `jump` now. While the game waits for a new one, it shows `...`.
- The next key, mouse button or gamepad button after `change_key` belongs to that action alone and does nothing else. The game keeps it for the next time. A new key replaces the action's keys and mouse buttons, and a new gamepad button its gamepad buttons.
- `usual_keys()` gives every action the keys of the scene again. Offer it beside `change_key`, because a key that the player picks for jumping is gone from walking.
- Escape changes nothing and leaves the key as it was. So a player can't lose the way to a menu that opens with it.
- Without a `bind` for Escape, that key ends the game. So bind it when the game has a menu, and offer `quit()` there.
- `Screen` decides from the first frame on. Without one, `window fullscreen=true` in the scene starts with the full screen. With a [`Saved`](noira-levels.md#best-scores-and-saved-progress) beside it, the next start has the screen as the player left it.

## Looking around with the mouse

A `Mouse` holds the mouse: its arrow is gone, it can't leave the window, and moving it turns a `FirstPerson` or `Orbit` camera.

```text
bind menu Escape
[game]
Mouse turn=0.1
[camera]
Camera3d y=1.6
FirstPerson speed=4
```

```
on tick
  if pressed("menu")
    game.Mouse.hold = not game.Mouse.hold
```

- `turn` is how many degrees the camera turns for each dot that the mouse moves. For something else, `dx` and `dy` are the dots of this frame.
- Set `hold = false` while a menu is open, so that the player can click.
- Escape and leaving the window always free the mouse, whatever the rules say. The next click gives it back to the game and does nothing else.
- A recording, a test and a script never take the real mouse or the whole screen. A script moves a held mouse with `{"cmd":"look","x":120,"y":-30}`.

`examples/range` is a small shooting range with all of it. Its `Ray` starts at the eye and says what a shot meets.
