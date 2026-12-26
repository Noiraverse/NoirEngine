# NoirEngine input

Keys, the mouse, gamepads and players who change their keys. The main reference is [api.md](api.md).

## Bindings and actions

A scene binds keys to actions before its first entity:

```
bind left A Left
bind right D Right
bind jump Space W
bind fire MouseLeft
```

Keys are `A`-`Z`, `0`-`9`, `Space`, `Enter`, `Tab`, `Backspace`, `Delete`, `Escape`, `F1`-`F12`, `Left`, `Right`, `Up`, `Down`, `Shift`, `Ctrl`, `Alt`, `MouseLeft`, `MouseRight` and `MouseMiddle`. Gamepad buttons go by position, so `PadA` is the bottom face button on any pad: `PadA`, `PadB`, `PadX`, `PadY`, `PadLB`, `PadRB`, `PadLT`, `PadRT`, `PadStart`, `PadSelect`, `PadUp`, `PadDown`, `PadLeft`, `PadRight`, `PadL3` and `PadR3`. Escape quits the game unless the scene binds it, so `bind pause Escape` gives a game its own pause menu. Rules then end the game with `quit()`. Action names use lowercase letters, digits and `_`.

Each frame turns into action strings that replays record: `jump` when a bound key goes down, `jump:up` when it comes up, and `pointer:X,Y` when the mouse moves (in world units). Rules ask `pressed("jump")` in the frame it started, and `held("left")` while it lasts.

To let players pick a key, rules call `change_key("jump")`. The next key or mouse button they press becomes `jump`'s only key, comes off any other action, and doesn't act. The action keeps its gamepad buttons, and Escape changes nothing. The keys are saved in `bindings.txt` beside the scene. Saved lines for actions the scene no longer has are skipped, and so are damaged ones, which leave the action the scene's keys. `usual_keys()` gives all actions the scene's keys back.

`<key jump>` in a `Text` or a `Button` shows the first key of that action, and `...` while the game waits for the player to pick one. Only the picture has it: the state keeps the text as it was written, and the game plays the same with any keys.

`Mouse` holds the mouse for looking around, with `hold`, `turn`, `dx` and `dy`, and `Screen full=true` fills the screen. [How they work](noira-screen.md#the-window-and-its-keys). Replays have it as `look:120.00,-30.00`.

## The mouse and sticks as components

`Pointer` and `Sticks` hold the same as fields, which is how [rules in Noira](noira-screen.md#the-mouse-and-gamepad-sticks) read them. Put them on any entity:

| Component | Fields, filled in right after input |
|---|---|
| `Pointer` | `x`, `y`: where the mouse is in the world; `seen`: false until it has moved once; `over`: whether it's on this entity's `Sprite`, however that is turned |
| `Sticks` | `left_x`, `left_y`, `right_x`, `right_y`: -1 to 1, with y down |

The mouse keeps its place on the screen when the camera moves, so `x` and `y` change with the camera.

## Touch

A scene can have `TouchButton` and `TouchPad`, for games on phones. They aren't drawn yet, because the engine only has windows on Windows so far. Give keys to the same actions with `bind`.

## Two players

Start each player's actions with `p1_` or `p2_`, and both can play on one keyboard, as in `examples/volley`:

```
bind p1_up W
bind p1_down S
bind p2_up Up
bind p2_down Down
bind again Enter
```

Playing over the network ended with v0.0.355 and is on the [roadmap](roadmap.md).

## Moving without rules

The `Move` component steers an entity by itself: `Move left=left right=right up=up down=down speed=120` sets its `Velocity` from the held actions, or from the left stick when no key is held. Leave a direction empty (`up=`) to lock that axis.
