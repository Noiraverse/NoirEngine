//! Player input as actions.
//!
//! A scene binds keys to action names (`bind jump Space W`). Each frame the
//! runner hands the world that frame's action strings, which replays record
//! like any other input:
//!
//! - `jump`: the action started (key down).
//! - `jump:up`: it stopped (key up).
//! - `pointer:X,Y`: the mouse moved to world position X, Y. `pointer:X,Y@SX,SY,W,H` also says where
//!   that is on a screen W x H units large, for menus with an [`Anchor`](crate::components::Anchor).
//! - `stick:left:X,Y` and `stick:right:X,Y`: a gamepad stick moved, each
//!   axis -1 to 1 with y down, as the world's y is.
//! - `look:X,Y`: the mouse moved by that many dots while the game holds it, see [`Mouse`].
//! - `click:ID`: the menu button with that id was pressed.
//! - `type:TEXT`: the player typed that into a field, see [`TYPE`](crate::ui::TYPE).
//!
//! [`update`] turns them into the [`Input`] resource, which systems read
//! with [`Input::held`], [`Input::pressed`] and [`Input::released`].

use std::collections::{BTreeMap, BTreeSet};

use crate::components::Velocity;
use crate::scene::{Fields, SceneComponent};
use crate::{Component, World};

/// Key names `bind` accepts, besides `A`-`Z` and `0`-`9`. Escape quits
/// unless the scene binds it to an action.
pub const NAMED_KEYS: [&str; 44] = [
    "Space",
    "Enter",
    "Tab",
    "Backspace",
    "Left",
    "Right",
    "Up",
    "Down",
    "Shift",
    "Ctrl",
    "Alt",
    "MouseLeft",
    "MouseRight",
    "MouseMiddle",
    "Delete",
    "Escape",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    // Gamepad buttons, by position: A is the bottom face button on any pad.
    "PadA",
    "PadB",
    "PadX",
    "PadY",
    "PadLB",
    "PadRB",
    "PadLT",
    "PadRT",
    "PadStart",
    "PadSelect",
    "PadUp",
    "PadDown",
    "PadLeft",
    "PadRight",
    "PadL3",
    "PadR3",
];

/// The canonical spelling of a key name, matched without case: `space` is
/// `Space`, `w` is `W`. `None` for names `bind` doesn't know.
pub fn key_name(name: &str) -> Option<String> {
    let mut c = name.chars();
    if let (Some(ch), None) = (c.next(), c.next())
        && ch.is_ascii_alphanumeric()
    {
        return Some(ch.to_ascii_uppercase().to_string());
    }
    NAMED_KEYS
        .iter()
        .find(|k| k.eq_ignore_ascii_case(name))
        .map(|k| k.to_string())
}

/// True for names an action may have: lowercase letters, digits and `_`.
pub fn valid_action(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Insert as a resource to rebind an action: the next key or mouse button
/// the player presses becomes that action's only key (and leaves any other
/// action it was on), instead of acting. A key leaves the action its gamepad buttons, a gamepad
/// button leaves it its keys, and Escape changes nothing. The runner then removes it and
/// saves the bindings to `bindings.txt` beside the scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebind(pub String);

/// A resource game code inserts to end the game, as Escape does when the
/// scene doesn't bind it: `world.insert_resource(Quit)`. A game that binds
/// Escape to a pause menu uses this for its "quit" choice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quit;

/// The keys that each action has now, for texts that name them. See [`with_keys`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keys(pub Bindings);

/// The keys that each action has in the scene, whatever the player picked since.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsualKeys(pub Bindings);

/// Insert as a resource to give every action the keys of the scene again. The runner then removes
/// it, and what the player had picked is forgotten.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResetKeys;

/// How a text names the key of an action: `<key jump>`.
const KEY: &str = "<key ";

/// The actions that `text` names a key of, as in `<key jump>`.
pub fn keys_in(text: &str) -> Vec<&str> {
    let ends = |part: &'_ str| part.find('>');
    let parts = text.split(KEY).skip(1);
    parts.filter_map(|p| p.get(..ends(p)?)).collect()
}

/// `text` as the player sees it: each `<key jump>` is the first key of that action, or `...` while
/// the game waits for the player to pick one. Only the picture shows it, and the game goes on
/// having the text as it was written, so it plays the same whatever keys the player has.
pub fn with_keys<'a>(world: &World, text: &'a str) -> std::borrow::Cow<'a, str> {
    let actions = keys_in(text);
    if actions.is_empty() {
        return text.into();
    }
    let binds = world.resource::<Keys>();
    let mut out = text.to_string();
    for action in actions {
        let asks = world.resource::<Rebind>().is_some_and(|r| r.0 == action);
        let keys = binds.and_then(|k| k.0.iter().find(|(a, _)| a == action));
        let key = match keys.and_then(|(_, keys)| keys.first()) {
            _ if asks => "...",
            Some(key) => match key.as_str() {
                "MouseLeft" => "left mouse",
                "MouseRight" => "right mouse",
                "MouseMiddle" => "middle mouse",
                key => key,
            },
            None => "?",
        };
        out = out.replace(&format!("{KEY}{action}>"), &key.to_uppercase());
    }
    out.into()
}

crate::scene_component! {
    /// Holds the mouse while `hold` is true, for a game where moving it looks around: the arrow is
    /// gone and can't leave the window. `dx` and `dy` are how far the mouse moved in this frame, in
    /// dots, and 0 while it isn't held. A [`FirstPerson`](crate::space::FirstPerson) or
    /// [`Orbit`](crate::space::Orbit) camera then turns by `turn` degrees for each dot. Escape and
    /// leaving the window always free the mouse, and a click takes it back.
    #[derive(Copy)]
    pub struct Mouse { hold: bool = true, turn: f32 = 0.1, dx: f32 = 0.0, dy: f32 = 0.0 }
}

crate::scene_component! {
    /// The game's window: with `full` it fills the whole screen. Without a `Screen`, the scene's
    /// `window` line says that once at the start.
    #[derive(Copy)]
    pub struct Screen { full: bool = false }
}

/// Whether the game wants the mouse to itself.
pub fn holds_mouse(world: &World) -> bool {
    world.query::<Mouse>().iter().any(|(_, m)| m.hold)
}

/// How many degrees the camera turns in this frame, right and down, because the mouse moved.
pub fn mouse_turn(world: &World) -> [f32; 2] {
    let all = world.query::<Mouse>();
    let mouse = all.iter().find(|(_, m)| m.hold);
    mouse.map_or([0.0; 2], |(_, m)| [m.dx * m.turn, m.dy * m.turn])
}

/// Each action and the keys bound to it, as a scene's `bind` lines give.
pub type Bindings = Vec<(String, Vec<String>)>;

/// Binds `action` to exactly `keys`. Other actions keep theirs, so two
/// actions may share a key.
pub fn rebind(binds: &mut Bindings, action: &str, keys: &[&str]) -> Result<(), String> {
    let keys = keys
        .iter()
        .map(|k| key_name(k).ok_or_else(|| format!("unknown key `{k}`.")))
        .collect::<Result<Vec<_>, _>>()?;
    if !binds.iter().any(|(a, _)| a == action) {
        return Err(format!("this game has no action `{action}`."));
    }
    if let Some((_, ks)) = binds.iter_mut().find(|(a, _)| a == action) {
        *ks = keys;
    }
    Ok(())
}

/// The bindings as `bind` lines, which [`apply_bindings`] reads back.
pub fn bindings_text(binds: &Bindings) -> String {
    binds
        .iter()
        .map(|(a, ks)| format!("bind {a} {}\n", ks.join(" ")))
        .collect()
}

/// Applies saved `bind ACTION KEY...` lines over a scene's bindings.
/// Actions the game no longer has are skipped. A line that can't be read leaves the action its keys,
/// so an old or damaged file can't stop the game from loading. Returns what is wrong with those.
pub fn apply_bindings(binds: &mut Bindings, text: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let read = match words.as_slice() {
            [] => Ok(()),
            ["bind", action, ..] if !binds.iter().any(|(a, _)| a == action) => Ok(()),
            ["bind", action, keys @ ..] if !keys.is_empty() => rebind(binds, action, keys),
            _ => Err("expected `bind ACTION KEY...`.".into()),
        };
        wrong.extend(read.err().map(|e| format!("line {}: {e}", i + 1)));
    }
    wrong
}

/// The keys and buttons that are down, by their labels, with the actions that each one started. An
/// action with several keys goes on until the last of them is let go.
#[derive(Debug, Default, Clone)]
pub struct KeysDown(BTreeMap<String, Vec<String>>);

impl KeysDown {
    /// Whether a key that is down holds `action`.
    pub fn holds(&self, action: &str) -> bool {
        self.0.values().flatten().any(|a| a == action)
    }

    /// The labels of the keys that are down.
    pub fn labels(&self) -> impl Iterator<Item = &String> {
        self.0.keys()
    }

    /// What the keys that are down hold, each action once.
    pub fn actions(&self) -> Vec<String> {
        let mut all = Vec::new();
        for action in self.0.values().flatten() {
            if !all.contains(action) {
                all.push(action.clone());
            }
        }
        all
    }

    /// The key `label` went down, which is bound to `actions`. Gives those that start with it:
    /// not the ones that another key or a finger (`touched`) holds already.
    pub fn press(
        &mut self,
        label: &str,
        actions: &[String],
        touched: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        self.0.remove(label);
        let starts = |a: &&String| !self.holds(a) && !touched(a);
        let new = actions.iter().filter(starts).cloned().collect();
        self.0.insert(label.into(), actions.to_vec());
        new
    }

    /// The key `label` was let go. Gives what ends with it, such as `jump:up`. That goes by what its
    /// press started, and by `bound` for a key that wasn't down.
    pub fn release(
        &mut self,
        label: &str,
        bound: &[String],
        touched: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let started = self.0.remove(label).unwrap_or_else(|| bound.to_vec());
        let ends = |a: &&String| !self.holds(a) && !touched(a);
        started
            .iter()
            .filter(ends)
            .map(|a| format!("{a}:up"))
            .collect()
    }

    /// What the key `label` started, if it's down.
    pub fn started(&self, label: &str) -> Option<Vec<String>> {
        self.0.get(label).cloned()
    }

    /// Forgets a key without ending anything.
    pub fn forget(&mut self, label: &str) {
        self.0.remove(label);
    }
}

/// This frame's input, built by [`update`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Input {
    held: BTreeSet<String>,
    pressed: Vec<String>,
    released: Vec<String>,
    /// Last mouse position in world units, once the mouse has moved.
    pub pointer: Option<[f32; 2]>,
    /// The same place on the screen, from its top left corner, and the size of the screen, both in
    /// view units. It's there when something with an `Anchor` needs it.
    pub on_screen: Option<OnScreen>,
    /// Gamepad sticks, each axis -1 to 1 with y down; zero until moved.
    pub left_stick: [f32; 2],
    /// The right stick, like `left_stick`.
    pub right_stick: [f32; 2],
    /// How far the mouse moved in this frame while the game holds it, in dots.
    pub look: [f32; 2],
}

impl Input {
    /// True from the frame the action starts until the frame it stops.
    pub fn held(&self, action: &str) -> bool {
        self.held.contains(action)
    }
    /// True only on the frame the action started.
    pub fn pressed(&self, action: &str) -> bool {
        self.pressed.iter().any(|a| a == action)
    }
    /// Every action that is held or that started on this frame.
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.held.iter().chain(&self.pressed)
    }
    /// True only on the frame the action stopped.
    pub fn released(&self, action: &str) -> bool {
        self.released.iter().any(|a| a == action)
    }
}

/// Where the mouse is on the screen, in view units.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct OnScreen {
    /// From the top left corner.
    pub at: [f32; 2],
    /// How wide and high the screen is.
    pub size: [f32; 2],
}

/// Parses what follows the `@` in `pointer:X,Y@SX,SY,W,H`.
pub fn parse_on_screen(action: &str) -> Option<OnScreen> {
    let (_, screen) = action.strip_prefix("pointer:")?.split_once('@')?;
    let all: Vec<f32> = screen.split(',').map_while(|n| n.parse().ok()).collect();
    let [x, y, w, h] = all[..] else { return None };
    let fine = all.iter().all(|n| n.is_finite());
    fine.then_some(OnScreen {
        at: [x, y],
        size: [w, h],
    })
}

/// Parses `pointer:X,Y`, whatever it says about the screen.
pub fn parse_pointer(action: &str) -> Option<[f32; 2]> {
    let place = action.strip_prefix("pointer:")?;
    let place = match place.split_once('@') {
        Some((place, _)) => parse_on_screen(action).map(|_| place)?,
        None => place,
    };
    let (x, y) = place.split_once(',')?;
    let p = [x.parse().ok()?, y.parse().ok()?];
    p.iter().all(|v: &f32| v.is_finite()).then_some(p)
}

/// Parses `look:X,Y`.
pub fn parse_look(action: &str) -> Option<[f32; 2]> {
    let (x, y) = action.strip_prefix("look:")?.split_once(',')?;
    let p = [x.parse().ok()?, y.parse().ok()?];
    p.iter().all(|v: &f32| v.is_finite()).then_some(p)
}

/// Parses `stick:left:X,Y` or `stick:right:X,Y`: `(true for left, [x, y])`.
pub fn parse_stick(action: &str) -> Option<(bool, [f32; 2])> {
    let (side, xy) = action.strip_prefix("stick:")?.split_once(':')?;
    let left = match side {
        "left" => true,
        "right" => false,
        _ => return None,
    };
    let (x, y) = xy.split_once(',')?;
    let v: [f32; 2] = [x.parse().ok()?, y.parse().ok()?];
    v.iter()
        .all(|a| a.is_finite() && a.abs() <= 1.0)
        .then_some((left, v))
}

/// Reads this frame's actions into the [`Input`] resource. Runs first in a
/// scene's schedule.
pub fn update(world: &mut World) {
    let mut input = world.remove_resource::<Input>().unwrap_or_default();
    input.pressed.clear();
    input.released.clear();
    input.look = [0.0; 2];
    for a in world.actions() {
        // Those are for the menu.
        if a.starts_with(crate::ui::CLICK) || a.starts_with(crate::ui::TYPE) {
            continue;
        }
        if let Some(p) = parse_pointer(a) {
            input.pointer = Some(p);
            input.on_screen = parse_on_screen(a);
        } else if let Some([x, y]) = parse_look(a) {
            input.look = [input.look[0] + x, input.look[1] + y];
        } else if let Some((left, v)) = parse_stick(a) {
            *if left {
                &mut input.left_stick
            } else {
                &mut input.right_stick
            } = v;
        } else if let Some(name) = a.strip_suffix(":up") {
            input.held.remove(name);
            input.released.push(name.to_string());
        } else {
            input.held.insert(a.clone());
            input.pressed.push(a.clone());
        }
    }
    let look = input.look;
    world.insert_resource(input);
    for e in world.entities_with::<Mouse>() {
        let now = *world.get::<Mouse>(e).expect("listed");
        let [dx, dy] = if now.hold { look } else { [0.0; 2] };
        if [dx, dy] != [now.dx, now.dy] {
            world.insert(e, Mouse { dx, dy, ..now });
        }
    }
}

/// Steers an entity: its `Velocity` follows the held actions, `speed`
/// units a second along each axis. Paddles, frogs and ships.
#[derive(Debug, Clone, PartialEq)]
pub struct Move {
    /// Action that moves left.
    pub left: String,
    /// Action that moves right.
    pub right: String,
    /// Action that moves up.
    pub up: String,
    /// Action that moves down.
    pub down: String,
    /// Units per second along each axis.
    pub speed: f32,
}

impl Component for Move {
    const NAME: &'static str = "Move";
}

impl SceneComponent for Move {
    fn from_fields(f: &mut Fields) -> Result<Self, String> {
        let mut action = |key: &str| {
            let a = f.text(key, Some(key))?;
            if a.is_empty() || valid_action(&a) {
                Ok(a)
            } else {
                Err(format!("`{key}={a}`: action names use a-z, 0-9 and _."))
            }
        };
        Ok(Move {
            left: action("left")?,
            right: action("right")?,
            up: action("up")?,
            down: action("down")?,
            speed: f.f32("speed", Some(100.0))?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("left", self.left.clone()),
            ("right", self.right.clone()),
            ("up", self.up.clone()),
            ("down", self.down.clone()),
            ("speed", self.speed.to_string()),
        ]
    }
}

/// Sets each `Move` entity's `Velocity` from the held actions.
pub fn steer(world: &mut World) {
    let Some(input) = world.resource::<Input>().cloned() else {
        return;
    };
    // Keys win; with none held, the left stick steers any axis that has actions.
    let axis = |neg: &str, pos: &str, stick: f32| {
        let on = |a: &str| !a.is_empty() && input.held(a);
        match f32::from(on(pos)) - f32::from(on(neg)) {
            0.0 if !(neg.is_empty() && pos.is_empty()) => stick,
            keys => keys,
        }
    };
    for e in world.entities_with::<Move>() {
        let m = world.get::<Move>(e).expect("listed").clone();
        let v = Velocity {
            x: axis(&m.left, &m.right, input.left_stick[0]) * m.speed,
            y: axis(&m.up, &m.down, input.left_stick[1]) * m.speed,
        };
        world.insert(e, v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: &mut World, actions: &[&str]) {
        w.set_actions(actions.iter().map(|s| s.to_string()).collect());
        update(w);
    }

    #[test]
    fn the_mouse_moves_only_while_it_is_held() {
        let mut w = World::new(0);
        let e = w.spawn();
        w.insert(e, Mouse::default());
        let at = |w: &World| {
            let m = w.get::<Mouse>(e).unwrap();
            (m.dx, m.dy, mouse_turn(w))
        };
        frame(&mut w, &["look:10,-5", "look:2,1", "look:nan,1", "look:3"]);
        assert_eq!(at(&w), (12.0, -4.0, [12.0 * 0.1, -4.0 * 0.1]));
        frame(&mut w, &[]);
        assert_eq!(at(&w), (0.0, 0.0, [0.0; 2]));
        w.get_mut::<Mouse>(e).unwrap().hold = false;
        frame(&mut w, &["look:10,-5"]);
        assert_eq!(at(&w), (0.0, 0.0, [0.0; 2]));
        assert!(!holds_mouse(&w));
    }

    #[test]
    fn texts_name_the_keys_of_the_player() {
        let mut w = World::new(0);
        let says = |w: &World, t: &str| with_keys(w, t).into_owned();
        assert_eq!(says(&w, "JUMP: <key jump>"), "JUMP: ?");
        let keys = |k: &str| (k.to_string(), vec!["Space".to_string(), "W".to_string()]);
        w.insert_resource(Keys(vec![keys("jump"), keys("fire")]));
        assert_eq!(says(&w, "<key jump>, <key fire>!"), "SPACE, SPACE!");
        w.insert_resource(Rebind("jump".into()));
        assert_eq!(says(&w, "<key jump>, <key fire>!"), "..., SPACE!");
        assert_eq!(says(&w, "<key jump"), "<key jump");
        assert_eq!(says(&w, "a < b > <key >"), "a < b > ?");
    }

    #[test]
    fn press_hold_release_and_pointer() {
        let mut w = World::new(0);
        frame(&mut w, &["jump", "pointer:10.5,-2"]);
        let i = w.resource::<Input>().unwrap().clone();
        assert!(i.pressed("jump") && i.held("jump") && !i.released("jump"));
        assert_eq!(i.pointer, Some([10.5, -2.0]));
        frame(&mut w, &[]);
        let i = w.resource::<Input>().unwrap().clone();
        assert!(!i.pressed("jump") && i.held("jump"));
        assert_eq!(i.pointer, Some([10.5, -2.0]), "the pointer stays put");
        frame(&mut w, &["jump:up"]);
        let i = w.resource::<Input>().unwrap();
        assert!(i.released("jump") && !i.held("jump"));
    }

    #[test]
    fn key_names_and_actions() {
        assert_eq!(key_name("space").as_deref(), Some("Space"));
        assert_eq!(key_name("w").as_deref(), Some("W"));
        assert_eq!(key_name("7").as_deref(), Some("7"));
        assert_eq!(key_name("escape").as_deref(), Some("Escape"));
        assert_eq!(key_name("f12").as_deref(), Some("F12"));
        assert_eq!(key_name("F13"), None);
        assert!(valid_action("move_left2") && !valid_action("Left") && !valid_action(""));
        assert_eq!(parse_pointer("pointer:1,nan"), None);
        assert_eq!(parse_pointer("pointer:1,2@3,4,320,180"), Some([1.0, 2.0]));
        for wrong in ["", "3,4,320", "3,4,320,x", "3,4,320,180,1", "3,4,inf,180"] {
            assert_eq!(parse_pointer(&format!("pointer:1,2@{wrong}")), None);
        }
    }

    #[test]
    fn steer_follows_held_actions() {
        let mut w = World::new(0);
        let e = w.spawn();
        w.insert(
            e,
            Move {
                left: "left".into(),
                right: "right".into(),
                up: String::new(),
                down: String::new(),
                speed: 50.0,
            },
        );
        frame(&mut w, &["right"]);
        steer(&mut w);
        assert_eq!(w.get::<Velocity>(e).unwrap().x, 50.0);
        frame(&mut w, &["left"]);
        steer(&mut w);
        assert_eq!(w.get::<Velocity>(e).unwrap().x, 0.0, "both held cancel out");
        frame(&mut w, &["right:up"]);
        steer(&mut w);
        assert_eq!(w.get::<Velocity>(e).unwrap().x, -50.0);
    }
}
