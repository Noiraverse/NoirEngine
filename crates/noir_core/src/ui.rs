//! Menu widgets: buttons, sliders and lists, centered on the entity's
//! `Position`, that work with the mouse, keyboard and gamepad. Labels are
//! plain [`Text`](crate::components::Text).
//!
//! One widget has the focus at a time, starting with the first in entity
//! order. These actions drive them; a scene with widgets gets them bound
//! to these keys unless it binds them itself:
//!
//! | Action | Keys | Does |
//! |---|---|---|
//! | `ui_up`, `ui_down` | Up, Down, PadUp, PadDown | move the focus; in a list, move through its items first |
//! | `ui_left`, `ui_right` | Left, Right, PadLeft, PadRight | move a slider by its `step` |
//! | `ui_ok` | Enter, Space, PadA | press the focused button |
//! | `ui_click` | MouseLeft | press a button, pick a list item, or set a slider where the pointer is |
//!
//! Every widget has three switches. `focus` is true on the one with the
//! focus, and setting it moves the focus there. A widget that is `off` is
//! drawn darker and does nothing. A `hidden` one isn't there at all.
//!
//! Moving the mouse over a widget focuses it, and where widgets overlap the
//! one on top gets the mouse. A slider that was pressed follows the pointer
//! until the button is let go, wherever it moves. Mouse hits use the widget's
//! `Position` and the pointer, both in world units, so keep menus where
//! the camera has them (no moving camera, or an anchored one: not yet).

use crate::components::Position;
use crate::input::Input;
use crate::{Entity, World};

crate::scene_component! {
    /// A button `w` x `h` with `text` on it, each font pixel `size` units.
    /// `pressed` is true for the one frame it was clicked or activated;
    /// `clicks` counts every press.
    pub struct Button { text: String = "", w: f32 = 60.0, h: f32 = 14.0, size: f32 = 1.0, pressed: bool = false, clicks: u32 = 0, focus: bool = false, off: bool = false, hidden: bool = false }
}

crate::scene_component! {
    /// A horizontal slider `w` x `h` holding `value` between `min` and
    /// `max`; the arrows move it by `step`.
    pub struct Slider { w: f32 = 80.0, h: f32 = 8.0, min: f32 = 0.0, max: f32 = 1.0, value: f32 = 0.5, step: f32 = 0.1, focus: bool = false, off: bool = false, hidden: bool = false }
}

crate::scene_component! {
    /// A list of `items` separated by `|`, one row `h` high and `w` wide
    /// each, top row on the entity's position plus half the rows up.
    /// `selected` is the picked row, from 0.
    pub struct List { items: String = "", w: f32 = 80.0, h: f32 = 12.0, size: f32 = 1.0, selected: u32 = 0, focus: bool = false, off: bool = false, hidden: bool = false }
}

impl List {
    /// The items, one per row.
    pub fn rows(&self) -> Vec<&str> {
        if self.items.is_empty() {
            Vec::new()
        } else {
            self.items.split('|').collect()
        }
    }
}

/// The widget with the focus, and the last pointer position seen.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Focus {
    /// The focused widget, if any.
    pub entity: Option<Entity>,
    pointer: Option<[f32; 2]>,
    /// The slider the mouse pressed and still holds.
    held: Option<Entity>,
}

/// The actions widgets use and their default keys.
pub const DEFAULT_BINDS: [(&str, &[&str]); 6] = [
    ("ui_up", &["Up", "PadUp"]),
    ("ui_down", &["Down", "PadDown"]),
    ("ui_left", &["Left", "PadLeft"]),
    ("ui_right", &["Right", "PadRight"]),
    ("ui_ok", &["Enter", "Space", "PadA"]),
    ("ui_click", &["MouseLeft"]),
];

/// The three switches that every widget has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switches {
    /// It has the focus.
    pub focus: bool,
    /// It is drawn darker and does nothing.
    pub off: bool,
    /// It isn't drawn and does nothing.
    pub hidden: bool,
}

/// The switches of a widget. One entity can have several kinds of widgets,
/// and then the button counts before the slider, and the slider before the list.
pub fn switches(world: &World, e: Entity) -> Option<Switches> {
    macro_rules! look {
        ($($kind:ty),*) => {$(
            if let Some(w) = world.get::<$kind>(e) {
                return Some(Switches { focus: w.focus, off: w.off, hidden: w.hidden });
            }
        )*};
    }
    look!(Button, Slider, List);
    None
}

/// Before the id of a button, this is the action that presses it.
pub const CLICK: &str = "click:";

/// The button with this id, if a player could press it now. The error says why not.
pub fn button_named(world: &World, id: &str) -> Result<Entity, String> {
    let e = crate::scene::find(world, id).ok_or_else(|| format!("there is no `{id}`."))?;
    let b = world
        .get::<Button>(e)
        .ok_or_else(|| format!("`{id}` has no `Button`."))?;
    if b.hidden {
        return Err(format!("the button `{id}` is hidden."));
    }
    if b.off {
        return Err(format!("the button `{id}` is turned off."));
    }
    Ok(e)
}

fn set_focus(world: &mut World, e: Entity, on: bool) {
    // Only what changes is written, so a still menu costs nothing.
    if switches(world, e).is_none_or(|s| s.focus == on) {
        return;
    }
    if let Some(b) = world.get_mut::<Button>(e) {
        b.focus = on;
    } else if let Some(s) = world.get_mut::<Slider>(e) {
        s.focus = on;
    } else if let Some(l) = world.get_mut::<List>(e) {
        l.focus = on;
    }
}

/// Every widget, in entity order.
pub fn widgets(world: &World) -> Vec<Entity> {
    let mut v = world.entities_with::<Button>();
    v.extend(world.entities_with::<Slider>());
    v.extend(world.entities_with::<List>());
    v.sort();
    v.dedup();
    v
}

/// A widget's box as `[left, top, right, bottom]`.
pub fn bounds(world: &World, e: Entity) -> Option<[f32; 4]> {
    let p = world.get::<Position>(e)?;
    let (w, h) = if let Some(b) = world.get::<Button>(e) {
        (b.w, b.h)
    } else if let Some(s) = world.get::<Slider>(e) {
        (s.w, s.h)
    } else {
        let l = world.get::<List>(e)?;
        (l.w, l.h * l.rows().len() as f32)
    };
    Some([p.x - w / 2.0, p.y - h / 2.0, p.x + w / 2.0, p.y + h / 2.0])
}

fn inside(r: [f32; 4], p: [f32; 2]) -> bool {
    (r[0]..=r[2]).contains(&p[0]) && (r[1]..=r[3]).contains(&p[1])
}

/// Built-in system: moves the focus and works the widgets from this
/// frame's input. Runs after input in a scene's schedule.
pub fn update(world: &mut World) {
    for e in world.entities_with::<Button>() {
        world.get_mut::<Button>(e).expect("listed").pressed = false;
    }
    let mut shown = widgets(world);
    if shown.is_empty() {
        return;
    }
    shown.retain(|e| switches(world, *e).is_some_and(|s| !s.hidden));
    let all: Vec<Entity> = shown
        .iter()
        .copied()
        .filter(|e| switches(world, *e).is_some_and(|s| !s.off))
        .collect();
    let input = world.resource::<Input>().cloned().unwrap_or_default();
    let mut focus = world.resource::<Focus>().copied().unwrap_or_default();
    // The game gave the focus to another widget.
    let given = all
        .iter()
        .copied()
        .find(|e| Some(*e) != focus.entity && switches(world, *e).is_some_and(|s| s.focus));
    if given.is_some() {
        focus.entity = given;
    }
    if let Some(e) = focus.entity.filter(|e| !all.contains(e)) {
        // It was turned off or removed: the next one gets the focus.
        focus.entity = all.iter().copied().find(|other| *other > e);
    }
    if focus.entity.is_none() {
        focus.entity = all.first().copied();
    }
    if all.is_empty() {
        focus.held = None;
        focus.pointer = input.pointer;
        finish(world, focus);
        return;
    }
    let mut at = all
        .iter()
        .position(|e| Some(*e) == focus.entity)
        .unwrap_or(0);

    // The mouse: hovering focuses, clicking works the widget under it.
    let moved = input.pointer.is_some() && input.pointer != focus.pointer;
    focus.pointer = input.pointer;
    let hit = input.pointer.and_then(|p| {
        // The last one is drawn on top. One that is off covers what is below it.
        let top = shown
            .iter()
            .rfind(|e| bounds(world, **e).is_some_and(|r| inside(r, p)))?;
        Some((all.iter().position(|e| e == top)?, p))
    });
    if !input.held("ui_click") || focus.held.is_some_and(|e| !all.contains(&e)) {
        focus.held = None;
    }
    if focus.held.is_none()
        && let Some((i, p)) = hit
    {
        if moved || input.pressed("ui_click") {
            at = i;
        }
        let e = all[i];
        if input.pressed("ui_click") {
            if let Some(b) = world.get_mut::<Button>(e) {
                b.pressed = true;
                b.clicks += 1;
            }
            if let Some(r) = bounds(world, e)
                && let Some(l) = world.get_mut::<List>(e)
            {
                let row = ((p[1] - r[1]) / l.h.max(1e-3)) as u32;
                l.selected = row.min(l.rows().len().saturating_sub(1) as u32);
            }
            if world.get::<Slider>(e).is_some() {
                focus.held = Some(e);
            }
        }
    }
    if let (Some(e), Some(p)) = (focus.held, input.pointer)
        && let Some(r) = bounds(world, e)
        && let Some(s) = world.get_mut::<Slider>(e)
    {
        let t = ((p[0] - r[0]) / (r[2] - r[0]).max(1e-3)).clamp(0.0, 1.0);
        s.value = s.min + t * (s.max - s.min);
    }

    // Buttons that a script presses by name.
    let named: Vec<Entity> = world
        .actions()
        .iter()
        .filter_map(|a| button_named(world, a.strip_prefix(CLICK)?).ok())
        .collect();
    for e in named {
        if let Some(b) = world.get_mut::<Button>(e) {
            b.pressed = true;
            b.clicks += 1;
        }
        at = all.iter().position(|w| *w == e).unwrap_or(at);
    }

    // Keys and the gamepad.
    let e = all[at];
    if input.pressed("ui_ok")
        && let Some(b) = world.get_mut::<Button>(e)
    {
        b.pressed = true;
        b.clicks += 1;
    }
    let dx = f32::from(u8::from(input.pressed("ui_right")))
        - f32::from(u8::from(input.pressed("ui_left")));
    if dx != 0.0
        && let Some(s) = world.get_mut::<Slider>(e)
    {
        let (lo, hi) = (s.min.min(s.max), s.min.max(s.max));
        s.value = (s.value + dx * s.step).clamp(lo, hi);
    }
    let dy = i32::from(input.pressed("ui_down")) - i32::from(input.pressed("ui_up"));
    if dy != 0 {
        // A list takes the step itself until it runs off either end.
        let in_list = world.get_mut::<List>(e).is_some_and(|l| {
            let next = l.selected as i32 + dy;
            let fits = (0..l.rows().len() as i32).contains(&next);
            if fits {
                l.selected = next as u32;
            }
            fits
        });
        if !in_list {
            at = (at as i32 + dy).clamp(0, all.len() as i32 - 1) as usize;
        }
    }
    focus.entity = Some(all[at]);
    finish(world, focus);
}

/// Writes down which widget has the focus.
fn finish(world: &mut World, focus: Focus) {
    for e in widgets(world) {
        set_focus(world, e, focus.entity == Some(e));
    }
    world.insert_resource(focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: &mut World, actions: &[&str]) {
        w.set_actions(actions.iter().map(|s| s.to_string()).collect());
        crate::input::update(w);
        update(w);
    }

    fn put<T: crate::Component>(w: &mut World, y: f32, widget: T) -> Entity {
        let e = w.spawn();
        w.insert(e, Position { x: 100.0, y });
        w.insert(e, widget);
        e
    }

    #[test]
    fn a_slider_keeps_the_drag_until_the_button_is_let_go() {
        // PLAYBACK-5. The sliders run from x 60 to 140.
        let mut w = World::new(0);
        let a = put(&mut w, 50.0, Slider::default());
        let b = put(&mut w, 60.0, Slider::default());
        let value = |w: &World, e| w.get::<Slider>(e).unwrap().value;
        frame(&mut w, &["pointer:70,50", "ui_click"]);
        frame(&mut w, &["pointer:120,60"]);
        assert_eq!((value(&w, a), value(&w, b)), (0.75, 0.5));
        frame(&mut w, &["pointer:190,50"]);
        assert_eq!(value(&w, a), 1.0, "past the end");
        frame(&mut w, &["ui_click:up", "pointer:80,50"]);
        assert_eq!(value(&w, a), 1.0, "let go");
        frame(&mut w, &["pointer:10,10", "ui_click"]);
        frame(&mut w, &["pointer:70,50"]);
        assert_eq!(value(&w, a), 1.0, "pressed somewhere else");
    }

    fn focused(w: &World) -> Vec<Entity> {
        let mut all = widgets(w);
        all.retain(|e| switches(w, *e).unwrap().focus);
        let entity = w.resource::<Focus>().unwrap().entity;
        assert_eq!(all, Vec::from_iter(entity));
        all
    }

    #[test]
    fn a_widget_that_is_off_or_hidden_is_left_out() {
        let mut w = World::new(0);
        let a = put(&mut w, 20.0, Button::default());
        let b = put(&mut w, 50.0, Button::default());
        let c = put(&mut w, 80.0, Slider::default());
        w.get_mut::<Button>(b).unwrap().off = true;
        frame(&mut w, &["ui_down"]);
        assert_eq!(focused(&w), [c], "past the one that is off");
        frame(&mut w, &["ui_down:up", "pointer:100,50", "ui_click"]);
        assert_eq!(w.get::<Button>(b).unwrap().clicks, 0);
        assert_eq!(focused(&w), [c], "the mouse doesn't focus it");
        // One that is off covers what is under it. A hidden one doesn't.
        w.get_mut::<Position>(a).unwrap().y = 50.0;
        frame(&mut w, &["ui_click:up"]);
        frame(&mut w, &["ui_click"]);
        assert_eq!(w.get::<Button>(a).unwrap().clicks, 0);
        w.get_mut::<Button>(b).unwrap().hidden = true;
        frame(&mut w, &["ui_click:up"]);
        frame(&mut w, &["ui_click"]);
        assert_eq!(w.get::<Button>(a).unwrap().clicks, 1);
        assert_eq!(focused(&w), [a]);
        // The focus goes on to the next one, and to none when none is left.
        w.get_mut::<Button>(a).unwrap().off = true;
        frame(&mut w, &["ui_click:up"]);
        assert_eq!(focused(&w), [c]);
        w.get_mut::<Slider>(c).unwrap().hidden = true;
        frame(&mut w, &["ui_ok"]);
        assert_eq!(focused(&w), []);
        w.get_mut::<Button>(a).unwrap().off = false;
        frame(&mut w, &["ui_ok:up"]);
        assert_eq!(focused(&w), [a]);
    }

    #[test]
    fn a_game_moves_the_focus() {
        let mut w = World::new(0);
        let a = put(&mut w, 20.0, Button::default());
        let b = put(
            &mut w,
            50.0,
            Button {
                focus: true,
                ..Button::default()
            },
        );
        frame(&mut w, &["ui_ok"]);
        assert_eq!(focused(&w), [b]);
        assert_eq!(w.get::<Button>(b).unwrap().clicks, 1);
        w.get_mut::<Button>(a).unwrap().focus = true;
        frame(&mut w, &["ui_ok:up"]);
        assert_eq!(focused(&w), [a]);
        w.get_mut::<Button>(a).unwrap().focus = false;
        frame(&mut w, &[]);
        assert_eq!(focused(&w), [a], "one always has it");
    }

    #[test]
    fn a_click_goes_to_the_widget_on_top() {
        // PLAYBACK-8: later widgets draw over earlier ones.
        let mut w = World::new(0);
        let under = put(&mut w, 50.0, Button::default());
        let top = put(&mut w, 52.0, Button::default());
        frame(&mut w, &["pointer:100,51", "ui_click"]);
        let clicks = |e| w.get::<Button>(e).unwrap().clicks;
        assert_eq!((clicks(under), clicks(top)), (0, 1));
    }

    #[test]
    fn keys_move_focus_through_a_list_then_on() {
        let mut w = World::new(0);
        let mk = |w: &mut World, y: f32| {
            let e = w.spawn();
            w.insert(e, Position { x: 50.0, y });
            e
        };
        let b = mk(&mut w, 10.0);
        w.insert(b, Button::default());
        let l = mk(&mut w, 40.0);
        w.insert(
            l,
            List {
                items: "A|B".into(),
                ..List::default()
            },
        );
        let s = mk(&mut w, 70.0);
        w.insert(s, Slider::default());
        frame(&mut w, &["ui_ok"]);
        assert!(w.get::<Button>(b).unwrap().pressed);
        frame(&mut w, &["ui_ok:up", "ui_down"]);
        assert!(!w.get::<Button>(b).unwrap().pressed);
        assert_eq!(w.resource::<Focus>().unwrap().entity, Some(l));
        frame(&mut w, &["ui_down:up"]);
        frame(&mut w, &["ui_down"]);
        assert_eq!(w.get::<List>(l).unwrap().selected, 1);
        frame(&mut w, &["ui_down:up"]);
        frame(&mut w, &["ui_down"]);
        assert_eq!(w.resource::<Focus>().unwrap().entity, Some(s));
        frame(&mut w, &["ui_down:up", "ui_right"]);
        assert!((w.get::<Slider>(s).unwrap().value - 0.6).abs() < 1e-6);
    }
}
