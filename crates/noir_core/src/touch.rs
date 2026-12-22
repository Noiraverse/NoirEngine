//! Playing with fingers: on-screen controls that press a game's actions.
//!
//! A game needs nothing for this. [`controls`] reads its `bind` lines: the
//! actions on W, A, S, D or the arrows become a pad on the left, and the
//! rest become buttons on the right. A touch anywhere else is the mouse, so
//! menus and games played by clicking work as they are. A scene that wants
//! its own layout places [`TouchPad`] and [`TouchButton`] entities.
//!
//! Touches turn into the same actions as keys do before they reach the
//! world, so a replay recorded on a phone plays back on a PC.

use std::collections::{BTreeMap, BTreeSet};

use crate::World;
use crate::input::Bindings;

crate::scene_component! {
    /// A place to press for `action` on a touch screen. `x`
    /// and `y` are its middle, 0 to 1 across and down the screen, and `r` is
    /// half its width, in shares of the screen's shorter side. `label` is
    /// what it says; empty shows the action's name.
    pub struct TouchButton { action: String = "", x: f32 = 0.85, y: f32 = 0.8, r: f32 = 0.1, label: String = "" }
}

crate::scene_component! {
    /// A pad that presses up to two of its four actions at once, toward where
    /// the finger is. Placed like a [`TouchButton`]; an empty action leaves
    /// that way out.
    pub struct TouchPad { x: f32 = 0.18, y: f32 = 0.75, r: f32 = 0.18, left: String = "left", right: String = "right",
                          up: String = "", down: String = "" }
}

/// Which actions a [`Control`] presses.
#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    /// Left, right, up and down; empty for a way it doesn't have.
    Pad([String; 4]),
    /// One action, and what the button says.
    Button(String, String),
}

/// A control on the screen, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    /// What it presses.
    pub press: Press,
    /// Its middle.
    pub center: [f32; 2],
    /// Half its width and height.
    pub r: f32,
}

impl Control {
    fn covers(&self, at: [f32; 2], slack: f32) -> bool {
        (0..2).all(|i| (at[i] - self.center[i]).abs() <= self.r * slack)
    }

    /// The actions a finger at `at` presses.
    fn actions(&self, at: [f32; 2]) -> Vec<&str> {
        match &self.press {
            Press::Button(a, _) => vec![a],
            Press::Pad(ways) => {
                let [x, y] = [0, 1].map(|i| at[i] - self.center[i]);
                // Eight ways: an axis counts once it is past 0.41 of the other, half of 45 degrees.
                // The middle is dead, so a resting thumb goes nowhere.
                let far = x.abs().max(y.abs());
                let on = |v: f32, other: f32| far > self.r * 0.2 && v > other.abs() * 0.414;
                let held = [on(-x, y), on(x, y), on(-y, x), on(y, x)];
                let named = ways.iter().zip(held);
                named
                    .filter(|(a, on)| *on && !a.is_empty())
                    .map(|(a, _)| a.as_str())
                    .collect()
            }
        }
    }
}

/// Keys for left, right, up and down.
const WAYS: [[&str; 2]; 4] = [["A", "Left"], ["D", "Right"], ["W", "Up"], ["S", "Down"]];

/// The controls on a screen `size` pixels big: the scene's own if it has
/// any, else ones made from its `binds`.
pub fn controls(world: &World, binds: &Bindings, size: [f32; 2]) -> Vec<Control> {
    let short = size[0].min(size[1]);
    let place = |x: f32, y: f32, r: f32, press| Control {
        press,
        center: [x * size[0], y * size[1]],
        r: r * short,
    };
    let mut own: Vec<Control> = world
        .query::<TouchPad>()
        .into_iter()
        .map(|(_, p)| {
            let ways = [&p.left, &p.right, &p.up, &p.down].map(String::clone);
            place(p.x, p.y, p.r, Press::Pad(ways))
        })
        .collect();
    own.extend(world.query::<TouchButton>().into_iter().map(|(_, b)| {
        let label = if b.label.is_empty() {
            &b.action
        } else {
            &b.label
        };
        let press = Press::Button(b.action.clone(), label.clone());
        place(b.x, b.y, b.r, press)
    }));
    if !own.is_empty() {
        return own;
    }

    let on = |keys: &[String], any: &[&str]| keys.iter().any(|k| any.contains(&k.as_str()));
    // Tapping presses these, wherever the finger lands.
    let tapped = |keys: &[String]| on(keys, &["MouseLeft"]);
    // Jump is often on W as well as Space, and belongs under the other thumb.
    let button = |keys: &[String]| on(keys, &["Space", "Enter"]);
    let binds: Vec<_> = binds
        .iter()
        .filter(|(a, keys)| !a.starts_with("ui_") && !tapped(keys))
        .collect();
    let ways = WAYS.map(|keys| {
        let first = |k: &str| {
            binds
                .iter()
                .find(|(_, keys)| on(keys, &[k]) && !button(keys))
        };
        first(keys[0])
            .or_else(|| first(keys[1]))
            .map_or(String::new(), |(a, _)| a.clone())
    });
    let mut out = Vec::new();
    let r = short * 0.18;
    let edge = short * 0.05;
    if ways.iter().any(|a| !a.is_empty()) {
        out.push(Control {
            center: [edge + r, size[1] - edge - r],
            r,
            press: Press::Pad(ways.clone()),
        });
    }
    // Buttons fill rows of two from the bottom right corner.
    let r = short * 0.09;
    let rest = binds.iter().filter(|(a, _)| !ways.contains(a));
    for (i, (action, _)) in rest.enumerate() {
        let step = 2.0 * r + edge * 0.6;
        let (across, up) = ((i % 2) as f32, (i / 2) as f32);
        out.push(Control {
            center: [
                size[0] - edge - r - across * step,
                size[1] - edge - r - up * step,
            ],
            r,
            press: Press::Button(action.clone(), action.clone()),
        });
    }
    out
}

/// What a finger did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// It came down.
    Start,
    /// It slid.
    Move,
    /// It lifted, or the system took it.
    End,
}

/// What a touch means to the game.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// An action started (`jump`) or stopped (`jump:up`).
    Action(String),
    /// The mouse is now at this pixel.
    Pointer([f32; 2]),
    /// The left mouse button went down or up.
    Click(bool),
}

#[derive(Debug, Clone)]
enum Finger {
    /// On a control that covered it when it came down.
    On(Control, [f32; 2]),
    /// Playing the mouse.
    Mouse,
}

/// The fingers on the screen.
#[derive(Debug, Clone, Default)]
pub struct Touches {
    fingers: BTreeMap<u64, Finger>,
    held: BTreeSet<String>,
    /// Whether anyone has touched the screen, so controls should show.
    pub seen: bool,
}

impl Touches {
    /// Finger `id` came down, slid or lifted at pixel `at`. `controls` is
    /// what [`controls`] gives for the screen now.
    pub fn touch(&mut self, controls: &[Control], id: u64, phase: Phase, at: [f32; 2]) -> Vec<Act> {
        self.seen = true;
        let mut out = Vec::new();
        // A finger can't come down twice: the system lost its lift, so it lifted.
        // Otherwise the mouse button it held would stay down for good.
        if phase == Phase::Start && matches!(self.fingers.get(&id), Some(Finger::Mouse)) {
            self.fingers.remove(&id);
            out.push(Act::Click(false));
        }
        match (phase, self.fingers.get_mut(&id)) {
            (Phase::Start, _) => {
                // A little outside still counts: thumbs are wide. The nearest control wins.
                let far =
                    |c: &Control| (c.center[0] - at[0]).powi(2) + (c.center[1] - at[1]).powi(2);
                let hit = controls
                    .iter()
                    .filter(|c| c.covers(at, 1.2))
                    .min_by(|a, b| far(a).total_cmp(&far(b)));
                let taken = self.fingers.values().any(|f| matches!(f, Finger::Mouse));
                match hit {
                    Some(c) => {
                        self.fingers.insert(id, Finger::On(c.clone(), at));
                    }
                    // There is one mouse, so a second finger does nothing.
                    None if taken => {}
                    None => {
                        self.fingers.insert(id, Finger::Mouse);
                        out.extend([Act::Pointer(at), Act::Click(true)]);
                    }
                }
            }
            (Phase::Move, Some(Finger::On(_, was))) => *was = at,
            (Phase::Move, Some(Finger::Mouse)) => out.push(Act::Pointer(at)),
            (Phase::End, Some(Finger::Mouse)) => {
                self.fingers.remove(&id);
                out.extend([Act::Pointer(at), Act::Click(false)]);
            }
            (Phase::End, _) => {
                self.fingers.remove(&id);
            }
            (Phase::Move, None) => {}
        }
        // Two fingers may hold one action, which stops when the last one lets go.
        let now: BTreeSet<String> = self
            .fingers
            .values()
            .filter_map(|f| match f {
                Finger::On(c, at) => Some(c.actions(*at)),
                Finger::Mouse => None,
            })
            .flatten()
            .map(String::from)
            .collect();
        out.extend(
            self.held
                .difference(&now)
                .map(|a| Act::Action(format!("{a}:up"))),
        );
        out.extend(now.difference(&self.held).cloned().map(Act::Action));
        self.held = now;
        out
    }

    /// The actions fingers hold now.
    pub fn held(&self) -> impl Iterator<Item = &str> {
        self.held.iter().map(String::as_str)
    }

    /// Whether a finger holds `action`, to light its control up.
    pub fn holds(&self, action: &str) -> bool {
        self.held.contains(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [f32; 2] = [1000.0, 500.0];

    fn binds(lines: &str) -> Bindings {
        lines
            .lines()
            .map(|l| {
                let mut w = l.split(' ').map(String::from);
                (w.next().unwrap(), w.collect())
            })
            .collect()
    }

    fn act(a: &str) -> Act {
        Act::Action(a.into())
    }

    #[test]
    fn binds_become_a_pad_and_buttons() {
        let names = |lines: &str| -> Vec<Press> {
            controls(&World::new(0), &binds(lines), SCREEN)
                .into_iter()
                .map(|c| c.press)
                .collect()
        };
        let pad = |w: [&str; 4]| Press::Pad(w.map(String::from));
        let button = |a: &str| Press::Button(a.into(), a.into());
        assert_eq!(
            names("left A Left\nright D Right\njump Space W Up"),
            [pad(["left", "right", "", ""]), button("jump")]
        );
        assert_eq!(
            names(
                "up W Up\ndown S Down\nleft A\nright D\nturn_left Left Q\nturn_right Right E\nfire Space"
            ),
            [
                pad(["left", "right", "up", "down"]),
                button("turn_left"),
                button("turn_right"),
                button("fire")
            ]
        );
        // Tapping the screen is this game's only control, and menus take taps too.
        assert_eq!(
            names("fly Space W Up MouseLeft\nui_up Up\nui_click MouseLeft"),
            []
        );
    }

    #[test]
    fn controls_fit_on_any_screen_without_overlap() {
        let b = binds("up W\ndown S\nleft A\nright D\na E\nb Q\nc Space\nd F");
        for size in [SCREEN, [500.0, 1000.0], [800.0, 800.0]] {
            let all = controls(&World::new(0), &b, size);
            assert_eq!(all.len(), 5);
            for (i, c) in all.iter().enumerate() {
                for (k, len) in size.iter().enumerate() {
                    assert!(
                        c.center[k] - c.r >= 0.0 && c.center[k] + c.r <= *len,
                        "{c:?}"
                    );
                }
                for d in &all[i + 1..] {
                    let gap = (0..2)
                        .map(|k| (c.center[k] - d.center[k]).abs())
                        .fold(0.0, f32::max);
                    assert!(gap >= c.r + d.r, "{c:?} {d:?}");
                }
            }
        }
    }

    #[test]
    fn fingers_press_slide_and_let_go() {
        let b = binds("left A\nright D\nup W\ndown S\nfire Space");
        let all = controls(&World::new(0), &b, SCREEN);
        let (pad, fire) = (&all[0], &all[1]);
        let at = |x: f32, y: f32| [pad.center[0] + x * pad.r, pad.center[1] + y * pad.r];
        let mut t = Touches::default();
        assert_eq!(t.touch(&all, 1, Phase::Start, at(0.0, 0.05)), []);
        assert_eq!(t.touch(&all, 1, Phase::Move, at(0.8, 0.1)), [act("right")]);
        assert_eq!(t.touch(&all, 1, Phase::Move, at(0.7, -0.7)), [act("up")]);
        // A thumb that slides off the pad still steers, and a second finger fires.
        assert_eq!(t.touch(&all, 2, Phase::Start, fire.center), [act("fire")]);
        assert!(t.holds("fire") && t.holds("up"));
        assert_eq!(
            t.touch(&all, 1, Phase::Move, at(-3.0, 0.0)),
            [act("right:up"), act("up:up"), act("left")]
        );
        assert_eq!(
            t.touch(&all, 1, Phase::End, at(-3.0, 0.0)),
            [act("left:up")]
        );
        // Two fingers on one button: it stops with the second.
        assert_eq!(t.touch(&all, 3, Phase::Start, fire.center), []);
        assert_eq!(t.touch(&all, 2, Phase::End, fire.center), []);
        assert_eq!(t.touch(&all, 3, Phase::End, fire.center), [act("fire:up")]);
    }

    #[test]
    fn touches_elsewhere_are_the_mouse() {
        let all = controls(&World::new(0), &binds("left A\nfire Space"), SCREEN);
        let mut t = Touches::default();
        let p = [500.0, 100.0];
        assert_eq!(
            t.touch(&all, 7, Phase::Start, p),
            [Act::Pointer(p), Act::Click(true)]
        );
        assert_eq!(t.touch(&all, 8, Phase::Start, [400.0, 90.0]), []);
        assert_eq!(t.touch(&all, 8, Phase::End, [400.0, 90.0]), []);
        // Sliding over a button doesn't press it.
        let q = all[1].center;
        assert_eq!(t.touch(&all, 7, Phase::Move, q), [Act::Pointer(q)]);
        assert_eq!(
            t.touch(&all, 7, Phase::End, q),
            [Act::Pointer(q), Act::Click(false)]
        );
    }

    #[test]
    fn a_lost_lift_lets_the_mouse_go() {
        let all = controls(&World::new(0), &binds("left A\nfire Space"), SCREEN);
        let mut t = Touches::default();
        t.touch(&all, 7, Phase::Start, [500.0, 100.0]);
        let fire = all[1].center;
        assert_eq!(
            t.touch(&all, 7, Phase::Start, fire),
            [Act::Click(false), act("fire")]
        );
    }

    #[test]
    fn a_scene_can_place_its_own() {
        let s = crate::scene::load(
            "noir-scene 1\nbind go A\n[b]\nTouchButton action=go x=0.5 y=0.5 r=0.2 label=GO\n[p]\nTouchPad left=\"\" right=go\n",
            &crate::scene::Registry::new(),
            0,
        )
        .unwrap();
        let all = controls(&s.world, &s.binds, SCREEN);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].center, [500.0, 250.0]);
        assert_eq!(all[1].press, Press::Button("go".into(), "GO".into()));
    }
}
