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

To let the player pick a key, insert `noir_core::input::Rebind("jump".into())` as a resource. The next key or mouse button they press becomes `jump`'s only key, comes off any other action, and doesn't act. The action keeps its gamepad buttons, and Escape changes nothing. Agents can send `{"cmd":"rebind","action":"jump","keys":["W","Up"]}`. Either way, every binding is saved to `bindings.txt` beside the scene, and loading the scene applies it. Saved lines for actions the scene no longer has are skipped, and so are damaged ones, which leave the action the scene's keys.

`<key jump>` in a `Text` or a `Button` shows the first key of that action, and `...` while the game waits for the player to pick one. Only the picture has it: `query` gives the text as it was written, and the game plays the same with any keys.

`Mouse` holds the mouse for looking around, with `hold`, `turn`, `dx` and `dy`, and `Screen full=true` fills the screen. [How they work](noira-screen.md#the-window-and-its-keys). An agent moves a held mouse with `{"cmd":"look","x":120,"y":-30}`, in dots to the right and down, or with the MCP tool `noir_look`. Replays record it as `look:120.00,-30.00`.

## The mouse and sticks as components

`Pointer` and `Sticks` hold the same as fields, which is how [rules in Noira](noira-screen.md#the-mouse-and-gamepad-sticks) read them. Put them on any entity:

| Component | Fields, filled in right after input |
|---|---|
| `Pointer` | `x`, `y`: where the mouse is in the world; `seen`: false until it has moved once; `over`: whether it's on this entity's `Sprite`, however that is turned |
| `Sticks` | `left_x`, `left_y`, `right_x`, `right_y`: -1 to 1, with y down |

The mouse keeps its place on the screen when the camera moves, so `x` and `y` change with the camera.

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

## Two players, on one computer or two

Start each player's actions with `p1_` or `p2_`:

```
bind p1_up W
bind p1_down S
bind p2_up Up
bind p2_down Down
bind again Enter
```

That already plays on one keyboard. The same scene also plays online, with no other change. One player hosts and sends the other the address it prints:

```
noir run --scene examples/volley --host 7878
noir run --scene examples/volley --join 192.168.1.20
```

A game with its own code works the same way: `mygame run --host 7878`. Online, each computer moves only its own player, the host player 1 and the guest player 2, and either set of keys works for it. Actions without a prefix, such as `again`, belong to both.

Both computers run the whole game and exchange only the actions, so a game with a thousand objects sends no more than Pong does. Each action happens a few frames after its key, on the same frame on both, to give it time to cross. The engine measures the connection to pick that delay, from 2 to 12 frames, and logs it. If the other side falls behind, the game waits and says so.

The two games must match, or the host turns the guest away. Every 60 frames they also compare state hashes, and stop if those differ. Game code that breaks replays breaks online play too: don't use the clock, a random generator other than `world.rng`, or the order of a `HashMap`. `--record` saves both players' actions, and that replay plays on one computer.

What it can't do yet:

- More than two players, or a view of its own for each player. Both see the same screen.
- Mouse, gamepad sticks and typing for the guest. Its keys, gamepad buttons and touch buttons work.
- Web and Android players.
- Finding each other. On the same network the printed address is enough. Over the internet, the host's router has to forward the port, or both computers join the same VPN.
- Encryption or a password. Anyone who reaches the port before your friend can take the second place. They can only send player 2's actions, and the port closes once someone has joined.

`--host` and `--join` can't be combined with `--control` or `--replay`, scene edits don't reload during an online game, and rebinding a key in the middle of one isn't supported.

## Moving without code

The `Move` component steers an entity without code: `Move left=left right=right up=up down=down speed=120` sets its `Velocity` from the held actions, or from the left stick when no key is held. Leave a direction empty (`up=`) to lock that axis.

## From an agent

Over the control channel, `step` with `"watch":["ball"]` returns the named entities' position and velocity, and `"watch":["score.Text"]` returns all fields of a component. `type` writes into the `Field` with the focus: `{"cmd":"type","text":"MIRA"}`, where `\b` is Backspace. A replay keeps that as `type:MIRA`, with `%20` for a space. `press` taps a key or action (down now, up next frame), `hold` and `release` do one half each, `pointer` moves the mouse, and `stick` moves a gamepad stick: `{"cmd":"hold","key":"Left"}`, `{"cmd":"press","key":"PadA"}`, `{"cmd":"pointer","x":40,"y":90}`, `{"cmd":"stick","stick":"left","x":-0.5,"y":0}`. Stick moves replay as `stick:left:X,Y` actions. The MCP server has all but `stick` as `noir_type`, `noir_press`, `noir_hold`, `noir_release` and `noir_pointer`.
