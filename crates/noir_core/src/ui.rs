//! Menu widgets: buttons, sliders, lists and fields to type in, centered on the entity's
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
//! drawn darker and does nothing. A `hidden` one isn't there at all. With a [`Page`], a widget is
//! there only while [`Pages`] has that page open.
//!
//! Moving the mouse over a widget focuses it, and where widgets overlap the
//! one on top gets the mouse. A slider that was pressed follows the pointer
//! until the button is let go, wherever it moves. A widget with an [`Anchor`] stays on the
//! screen, over everything in the world, wherever the camera goes.

use crate::components::{Anchor, Margin, Position};
use crate::input::{Input, OnScreen};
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

crate::scene_component! {
    /// A box `w` x `h` that the player types into. With the focus, letters go to the end of `text`
    /// and Backspace takes the last one away, and those keys do nothing else in the game.
    /// It takes `most` characters. `hint` is what it shows while it's empty and doesn't have the focus.
    /// `entered` is true for the one frame in which Enter was pressed.
    pub struct Field { text: String = "", hint: String = "", most: u32 = 16, w: f32 = 100.0, h: f32 = 14.0, size: f32 = 1.0, entered: bool = false, focus: bool = false, off: bool = false, hidden: bool = false }
}

/// Before what the player typed, this is the action that brings it to the [`Field`] with the focus.
/// Anything but letters and digits is written as `%` and the two hexadecimal digits of each byte,
/// so that it has no spaces: `type:KHOA%20V`. `%08` is Backspace.
pub const TYPE: &str = "type:";

/// The action for typing `text`, without what a field can't take. A `\u{8}` in it is Backspace.
/// `None` when nothing is left.
pub fn type_action(text: &str) -> Option<String> {
    let mut out = String::from(TYPE);
    for c in text.chars().filter(|c| !c.is_control() || *c == '\u{8}') {
        if c.is_alphanumeric() {
            out.push(c);
        } else {
            let mut bytes = [0; 4];
            for b in c.encode_utf8(&mut bytes).bytes() {
                out += &format!("%{b:02X}");
            }
        }
    }
    (out.len() > TYPE.len()).then_some(out)
}

/// What a [`type_action`] types, or `None` if it isn't one.
pub fn typed(action: &str) -> Option<String> {
    let mut parts = action.strip_prefix(TYPE)?.split('%');
    let mut out = parts.next()?.as_bytes().to_vec();
    for part in parts {
        out.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        out.extend(part[2..].bytes());
    }
    let out = String::from_utf8(out).ok().filter(|t| !t.is_empty())?;
    let fits = |c: char| c == '\u{8}' || !(c.is_control() || c.is_whitespace() && c != ' ');
    out.chars().all(fits).then_some(out)
}

/// Whether what the player types goes to a [`Field`] now.
pub fn is_typing(world: &World) -> bool {
    world.knows::<Field>()
        && world
            .resource::<Focus>()
            .and_then(|f| world.get::<Field>(f.entity?))
            .is_some_and(|f| f.focus && !f.off && !f.hidden)
}

/// Takes the last letter off, with the accents and joined signs that belong to it.
fn erase(text: &mut String) {
    let joiner = '\u{200d}';
    let part = |c| matches!(c, '\u{300}'..='\u{36f}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}');
    while let Some(c) = text.pop() {
        if c != joiner && !part(c) && !text.ends_with(joiner) {
            break;
        }
    }
}

impl Field {
    /// The end of the text that fits into the box, with `_` after it when `blink` is true.
    pub fn visible(&self, blink: bool) -> String {
        let room = ((self.w - 6.0) / (6.0 * self.size.max(1e-3))).max(1.0) as usize;
        let count = self.text.chars().count();
        let skip = (count + usize::from(self.focus)).saturating_sub(room);
        let mut out: String = self.text.chars().skip(skip).collect();
        if blink {
            out.push('_');
        }
        out
    }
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
    on_screen: Option<OnScreen>,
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

crate::scene_component! {
    /// Which page of the menus is open, such as `"title"` or `"pause"`. See [`Page`].
    pub struct Pages { now: String = "" }
}

crate::scene_component! {
    /// The pages an entity is on, with spaces between them. While [`Pages`] says another one,
    /// its widget, text, sprite, line and ring aren't there. Everything else about it goes on.
    pub struct Page { on: String = "" }
}

/// Whether an entity can be seen on the page that is open now.
pub fn on_page(world: &World, e: Entity) -> bool {
    let Some(page) = world
        .knows::<Page>()
        .then(|| world.get::<Page>(e))
        .flatten()
    else {
        return true;
    };
    let pages = world.query::<Pages>();
    let now = pages.first();
    now.is_none_or(|(_, p)| page.on.split_whitespace().any(|name| name == p.now))
}

/// Those that are on other pages than the one that is open, in entity order.
pub fn on_other_pages(world: &World) -> Vec<Entity> {
    if !world.knows::<Page>() {
        return Vec::new();
    }
    let mut v = world.entities_with::<Page>();
    v.retain(|e| !on_page(world, *e));
    v
}

/// The three switches that every widget has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switches {
    /// It has the focus.
    pub focus: bool,
    /// It is drawn darker and does nothing.
    pub off: bool,
    /// It isn't drawn and does nothing, or it is on another page.
    pub hidden: bool,
}

/// The switches of a widget. One entity can have several kinds of widgets,
/// and then the button counts before the slider, the slider before the list, and the list before the
/// field.
pub fn switches(world: &World, e: Entity) -> Option<Switches> {
    macro_rules! look {
        ($($kind:ty),*) => {$(
            if let Some(w) = world.get::<$kind>(e) {
                let hidden = w.hidden || !on_page(world, e);
                return Some(Switches { focus: w.focus, off: w.off, hidden });
            }
        )*};
    }
    look!(Button, Slider, List, Field);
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
    if b.hidden || !on_page(world, e) {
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
    } else if let Some(f) = world.get_mut::<Field>(e) {
        f.focus = on;
    }
}

/// Every widget, in entity order.
pub fn widgets(world: &World) -> Vec<Entity> {
    let mut v = world.entities_with::<Button>();
    v.extend(world.entities_with::<Slider>());
    v.extend(world.entities_with::<List>());
    v.extend(world.entities_with::<Field>());
    v.sort();
    v.dedup();
    v
}

/// How wide and high a widget is.
pub fn size(world: &World, e: Entity) -> Option<[f32; 2]> {
    Some(if let Some(b) = world.get::<Button>(e) {
        [b.w, b.h]
    } else if let Some(s) = world.get::<Slider>(e) {
        [s.w, s.h]
    } else if let Some(l) = world.get::<List>(e) {
        [l.w, l.h * l.rows().len() as f32]
    } else {
        let f = world.get::<Field>(e)?;
        [f.w, f.h]
    })
}

/// A widget's box as `[left, top, right, bottom]`, and the mouse. Both are in the world, or on the
/// screen for a widget with an [`Anchor`]. `None` if the mouse isn't known there.
fn reach(world: &World, e: Entity, input: &Input) -> Option<([f32; 4], [f32; 2])> {
    let [w, h] = size(world, e)?;
    let ([x, y], mouse) = match world.get::<Anchor>(e) {
        Some(a) => {
            let on = input.on_screen?;
            (a.place(world.get::<Margin>(e), [w, h], on.size), on.at)
        }
        None => {
            let p = world.get::<Position>(e)?;
            ([p.x, p.y], input.pointer?)
        }
    };
    let bounds = [x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0];
    Some((bounds, mouse))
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
    for e in world.entities_with::<Field>() {
        if world.get::<Field>(e).is_some_and(|f| f.entered)
            && let Some(f) = world.get_mut::<Field>(e)
        {
            f.entered = false;
        }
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
        (focus.pointer, focus.on_screen) = (input.pointer, input.on_screen);
        finish(world, focus);
        return;
    }
    let mut at = all
        .iter()
        .position(|e| Some(*e) == focus.entity)
        .unwrap_or(0);

    // The mouse: hovering focuses, clicking works the widget under it.
    let moved = input.pointer.is_some() && input.pointer != focus.pointer;
    // A camera that moves takes the mouse along in the world, but not on the screen.
    let moved_on_screen = input.on_screen.is_some() && input.on_screen != focus.on_screen;
    (focus.pointer, focus.on_screen) = (input.pointer, input.on_screen);
    // The last one is drawn on top, and those on the screen over the others. One that is off covers
    // what is below it.
    let under = |e: &&Entity| reach(world, **e, &input).is_some_and(|(r, p)| inside(r, p));
    let anchored = |e: &&Entity| world.get::<Anchor>(**e).is_some();
    let top = shown.iter().filter(anchored).rfind(under);
    let top = top.or_else(|| shown.iter().rfind(under));
    let hit = top.and_then(|top| all.iter().position(|e| e == top));
    let moved = if top.as_ref().is_some_and(anchored) {
        moved_on_screen
    } else {
        moved
    };
    if !input.held("ui_click") || focus.held.is_some_and(|e| !all.contains(&e)) {
        focus.held = None;
    }
    if focus.held.is_none()
        && let Some(i) = hit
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
            if let Some((r, p)) = reach(world, e, &input)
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
    if let Some(e) = focus.held
        && let Some((r, p)) = reach(world, e, &input)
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
    let typed: String = world.actions().iter().filter_map(|a| typed(a)).collect();
    if (!typed.is_empty() || input.pressed("ui_ok"))
        && let Some(f) = world.get_mut::<Field>(e)
    {
        let mut count = f.text.chars().count();
        for c in typed.chars() {
            if c == '\u{8}' {
                erase(&mut f.text);
                count = f.text.chars().count();
            } else if count < f.most as usize {
                f.text.push(c);
                count += 1;
            }
        }
        f.entered = input.pressed("ui_ok");
    }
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
    fn a_field_takes_what_is_typed() {
        for (text, action) in [
            ("KHOA V", "type:KHOA%20V"),
            ("é:up", "type:é%3Aup"),
            ("\u{8}", "type:%08"),
            ("100%", "type:100%25"),
            ("Ế\r\n", "type:Ế"),
        ] {
            assert_eq!(type_action(text).as_deref(), Some(action));
            assert_eq!(typed(action).unwrap(), text.trim_end());
        }
        assert_eq!(type_action("\r"), None);
        for wrong in [
            "type:", "type:%", "type:%4", "type:%zz", "type:%FF", "type:%0A", "jump",
        ] {
            assert_eq!(typed(wrong), None, "{wrong}");
        }
        let mut w = World::new(0);
        assert!(!is_typing(&w));
        let field = |most| Field {
            most,
            ..Field::default()
        };
        let name = put(&mut w, 20.0, field(4));
        let other = put(&mut w, 50.0, field(9));
        let ok = put(&mut w, 80.0, Button::default());
        frame(&mut w, &["type:AB", "type:C"]);
        assert!(is_typing(&w));
        frame(&mut w, &["type:D%C3%89", "ui_ok"]);
        let text = |w: &World, e| w.get::<Field>(e).unwrap().text.clone();
        assert_eq!(text(&w, name), "ABCD");
        assert!(w.get::<Field>(name).unwrap().entered);
        frame(&mut w, &["type:%08%08%08%08%08X", "ui_ok:up"]);
        assert_eq!(text(&w, name), "X");
        assert!(!w.get::<Field>(name).unwrap().entered);
        frame(&mut w, &["ui_down"]);
        frame(&mut w, &["type:LONGER%20TEXT", "ui_down:up"]);
        assert_eq!([text(&w, name), text(&w, other)], ["X", "LONGER TE"]);
        let mut f = w.get::<Field>(other).unwrap().clone();
        f.w = 6.0 + 5.0 * 6.0;
        assert_eq!(f.visible(true), "R TE_");
        frame(&mut w, &["ui_down"]);
        assert!(w.get::<Button>(ok).unwrap().focus && !is_typing(&w));
        frame(&mut w, &["type:Y"]);
        assert_eq!([text(&w, name), text(&w, other)], ["X", "LONGER TE"]);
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
    fn a_widget_with_an_anchor_is_where_the_screen_has_it() {
        let mut w = World::new(0);
        let below = put(&mut w, 50.0, Button::default());
        let corner = w.spawn();
        w.insert(corner, Button::default());
        w.insert(
            corner,
            Anchor {
                x: 1.0,
                y: 0.0,
                dx: 0.0,
                dy: 0.0,
            },
        );
        w.insert(corner, Margin { size: 10.0 });
        let clicks = |w: &World, e| w.get::<Button>(e).unwrap().clicks;
        // It is 60 x 14 and 10 from the edges of a screen 400 wide. The world is somewhere else.
        frame(&mut w, &["pointer:900,900@331,11,400,180", "ui_click"]);
        assert_eq!((clicks(&w, corner), clicks(&w, below)), (1, 0));
        frame(&mut w, &["ui_click:up", "pointer:900,900@329,11,400,180"]);
        frame(&mut w, &["ui_click"]);
        assert_eq!(clicks(&w, corner), 1, "left of it");
        // It is over those in the world.
        frame(&mut w, &["ui_click:up", "pointer:100,50@360,17,400,180"]);
        assert_eq!(focused(&w), [corner]);
        // The camera takes the mouse along in the world, but that is no move on the screen.
        frame(&mut w, &["ui_up"]);
        assert_eq!(focused(&w), [below]);
        frame(&mut w, &["ui_up:up", "pointer:300,50@360,17,400,180"]);
        assert_eq!(focused(&w), [below]);
        // Nothing says where the screen is.
        frame(&mut w, &["pointer:360,17", "ui_click"]);
        assert_eq!(clicks(&w, corner), 1);
    }

    #[test]
    fn a_widget_is_there_only_on_its_pages() {
        let mut w = World::new(0);
        let on = |on: &str| Page { on: on.into() };
        let play = put(&mut w, 50.0, Button::default());
        w.insert(play, on("title"));
        let back = put(&mut w, 50.0, Button::default());
        w.insert(back, on("settings"));
        let more = put(&mut w, 100.0, Button::default());
        w.insert(more, on("title pause"));
        // Without a `Pages`, all of them are there.
        assert_eq!(on_other_pages(&w), []);
        let game = w.spawn();
        let open = |w: &mut World, now: &str| w.insert(game, Pages { now: now.into() });
        open(&mut w, "title");
        assert_eq!(on_other_pages(&w), [back]);
        // The two are at the same place, and the one that is there gets the click.
        frame(&mut w, &["pointer:100,50", "ui_click"]);
        let clicks = |w: &World, e| w.get::<Button>(e).unwrap().clicks;
        assert_eq!((clicks(&w, play), clicks(&w, back)), (1, 0));
        open(&mut w, "settings");
        frame(&mut w, &["ui_click:up"]);
        assert_eq!(focused(&w), [back]);
        frame(&mut w, &["ui_ok"]);
        assert_eq!((clicks(&w, play), clicks(&w, back)), (1, 1));
        // A name has to be the whole word.
        open(&mut w, "tit");
        assert_eq!(on_other_pages(&w), [play, back, more]);
        frame(&mut w, &["ui_ok:up"]);
        frame(&mut w, &["ui_ok"]);
        assert_eq!(clicks(&w, play) + clicks(&w, back) + clicks(&w, more), 2);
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

    #[test]
    fn a_letter_goes_with_what_belongs_to_it() {
        let after = |t: &str| {
            let mut t = t.to_string();
            erase(&mut t);
            t
        };
        assert_eq!(after("abế"), "ab");
        assert_eq!(after("abe\u{302}\u{301}"), "ab");
        assert_eq!(after("a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"), "a");
        assert_eq!(after("a\u{1f44b}\u{1f3fd}"), "a");
        assert_eq!((after("a"), after("")), (String::new(), String::new()));
    }
}
