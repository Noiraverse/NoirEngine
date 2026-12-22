# NoirEngine input

Keys, the mouse, rebinding and the control channel. The main reference is [api.md](api.md).

## Bindings and actions

A scene binds keys to actions before its first entity:

```
bind left A Left
bind right D Right
bind jump Space W
bind fire MouseLeft
```

Keys are `A`-`Z`, `0`-`9`, `Space`, `Enter`, `Tab`, `Backspace`, `Delete`, `Escape`, `F1`-`F12`, `Left`, `Right`, `Up`, `Down`, `Shift`, `Ctrl`, `Alt`, `MouseLeft`, `MouseRight` and `MouseMiddle`. Gamepad buttons go by position, so `PadA` is the bottom face button on any pad: `PadA`, `PadB`, `PadX`, `PadY`, `PadLB`, `PadRB`, `PadLT`, `PadRT`, `PadStart`, `PadSelect`, `PadUp`, `PadDown`, `PadLeft`, `PadRight`, `PadL3` and `PadR3`. Escape quits the game unless the scene binds it, so `bind pause Escape` gives a game its own pause menu. Game code then quits with `world.insert_resource(noir_core::input::Quit)`. Action names use lowercase letters, digits and `_`.

Each frame turns into action strings that replays record: `jump` when a bound key goes down, `jump:up` when it comes up, and `pointer:X,Y` when the mouse moves (in world units). The first system of every scene, `noir_core::input::update`, keeps the `Input` resource:

```rust
let input = world.resource::<noir_core::input::Input>().unwrap();
input.pressed("jump");  // only on the frame it started
input.held("left");     // from start until it stops
input.released("fire"); // only on the frame it stopped
input.pointer;          // Some([x, y]) once the mouse has moved
input.left_stick;       // [x, y], each -1 to 1 with y down; also right_stick
```

To let the player pick a key, insert `noir_core::input::Rebind("jump".into())` as a resource. The next key or mouse button they press becomes `jump`'s only key, comes off any other action, and doesn't act. Agents can send `{"cmd":"rebind","action":"jump","keys":["W","Up"]}`. Either way, every binding is saved to `bindings.txt` beside the scene, and loading the scene applies it. Saved lines for actions the scene no longer has are skipped.

## Touch

On a touch screen, a game gets controls made from its `bind` lines. Actions on W, A, S and D or the arrow keys become a pad at the bottom left, and the other actions become buttons at the bottom right. An action on `Space` or `Enter` is always a button. A touch anywhere else is the mouse, so menus and games played by clicking need no controls. On Android they show from the start. Elsewhere they appear at the first touch.

To lay them out yourself, put these in the scene. Any one of them replaces all the automatic ones:

```
[pad]
TouchPad left=left right=right up= down=
[jump]
TouchButton action=jump x=0.88 y=0.8 r=0.12 label=JUMP
```

`TouchButton` presses one action and shows its `label`, or the action's name without one. `x` and `y` are the middle, 0 to 1 across and down the screen, and `r` is half the width as a share of the screen's shorter side. A `TouchPad` presses up to two of its `left`, `right`, `up` and `down` actions at once. By default it has only `left` and `right`.

Touches become the same actions as keys, so replays store them the same way.

An agent can play with fingers too: `{"cmd":"touch","phase":"start","x":590,"y":310}`, then `"phase":"move"` or `"phase":"end"`. `x` and `y` are pixels of a 640x360 screenshot, `finger` (0 by default) tells several fingers apart, and the reply lists the actions it started or stopped. The controls show in `screenshot` after the first touch. The MCP tool is `noir_touch`.

## Moving without code

The `Move` component steers an entity without code: `Move left=left right=right up=up down=down speed=120` sets its `Velocity` from the held actions, or from the left stick when no key is held. Leave a direction empty (`up=`) to lock that axis.

## From an agent

Over the control channel, `step` with `"watch":["ball"]` returns the named entities' position and velocity. `press` taps a key or action (down now, up next frame), `hold` and `release` do one half each, `pointer` moves the mouse, and `stick` moves a gamepad stick: `{"cmd":"hold","key":"Left"}`, `{"cmd":"press","key":"PadA"}`, `{"cmd":"pointer","x":40,"y":90}`, `{"cmd":"stick","stick":"left","x":-0.5,"y":0}`. Stick moves replay as `stick:left:X,Y` actions. The MCP server has all but `stick` as `noir_press`, `noir_hold`, `noir_release` and `noir_pointer`.
