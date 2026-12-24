//! Player input as actions.
//!
//! A scene binds keys to action names (`bind jump Space W`). Each frame the
//! runner hands the world that frame's action strings, which replays record
//! like any other input:
//!
//! - `jump`: the action started (key down).
//! - `jump:up`: it stopped (key up).
//! - `pointer:X,Y`: the mouse moved to world position X, Y.
//! - `stick:left:X,Y` and `stick:right:X,Y`: a gamepad stick moved, each
//!   axis -1 to 1 with y down, as the world's y is.
//! - `click:ID`: the menu button with that id was pressed.
//! - `type:TEXT`: the player typed that into a field, see [`TYPE`](crate::ui::TYPE).
//!
//! [`update`] turns them into the [`Input`] resource, which systems read
//! with [`Input::held`], [`Input::pressed`] and [`Input::released`].

use std::collections::BTreeSet;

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
/// action it was on), instead of acting. The runner then removes it and
/// saves the bindings to `bindings.txt` beside the scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebind(pub String);

/// A resource game code inserts to end the game, as Escape does when the
/// scene doesn't bind it: `world.insert_resource(Quit)`. A game that binds
/// Escape to a pause menu uses this for its "quit" choice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quit;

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
/// Actions the game no longer has are skipped, so an old file can't
/// stop it loading.
pub fn apply_bindings(binds: &mut Bindings, text: &str) -> Result<(), String> {
    for (i, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [] => {}
            ["bind", action, keys @ ..] => {
                if binds.iter().any(|(a, _)| a == action) {
                    rebind(binds, action, keys).map_err(|e| format!("line {}: {e}", i + 1))?;
                }
            }
            _ => return Err(format!("line {}: expected `bind ACTION KEY...`.", i + 1)),
        }
    }
    Ok(())
}

/// This frame's input, built by [`update`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Input {
    held: BTreeSet<String>,
    pressed: Vec<String>,
    released: Vec<String>,
    /// Last mouse position in world units, once the mouse has moved.
    pub pointer: Option<[f32; 2]>,
    /// Gamepad sticks, each axis -1 to 1 with y down; zero until moved.
    pub left_stick: [f32; 2],
    /// The right stick, like `left_stick`.
    pub right_stick: [f32; 2],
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

/// Parses `pointer:X,Y`.
pub fn parse_pointer(action: &str) -> Option<[f32; 2]> {
    let (x, y) = action.strip_prefix("pointer:")?.split_once(',')?;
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
    for a in world.actions() {
        // Those are for the menu.
        if a.starts_with(crate::ui::CLICK) || a.starts_with(crate::ui::TYPE) {
            continue;
        }
        if let Some(p) = parse_pointer(a) {
            input.pointer = Some(p);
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
    world.insert_resource(input);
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
