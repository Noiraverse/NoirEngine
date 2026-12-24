//! The mouse and the gamepad sticks as components, for rules that read
//! fields and not the [`Input`] resource.

use crate::World;
use crate::components::{Anchor, Angle, Margin, Position, Sprite};
use crate::input::{Input, OnScreen};
use crate::math;

crate::scene_component! {
    /// Where the mouse is, in world units, right after input. `seen` is false until it has moved
    /// once, and `over` says whether it's on this entity's `Sprite`.
    #[derive(Copy)]
    pub struct Pointer { x: f32 = 0.0, y: f32 = 0.0, seen: bool = false, over: bool = false }
}

crate::scene_component! {
    /// The sticks of a gamepad, each axis -1 to 1 with y down, and 0 in the middle.
    #[derive(Copy)]
    pub struct Sticks { left_x: f32 = 0.0, left_y: f32 = 0.0, right_x: f32 = 0.0, right_y: f32 = 0.0 }
}

/// System: fills in every [`Pointer`] and [`Sticks`]. Runs right after input, so rules see this
/// frame's.
pub fn aim(world: &mut World) {
    let pointers = world.entities_with::<Pointer>();
    let sticks = world.entities_with::<Sticks>();
    if pointers.is_empty() && sticks.is_empty() {
        return;
    }
    let Some(input) = world.resource::<Input>() else {
        return;
    };
    let (mouse, on_screen, [left_x, left_y], [right_x, right_y]) = (
        input.pointer,
        input.on_screen,
        input.left_stick,
        input.right_stick,
    );
    for e in pointers {
        // After a load the mouse hasn't moved yet, and is where the save has it.
        let old = *world.get::<Pointer>(e).expect("listed");
        let seen = old.seen || mouse.is_some();
        let [x, y] = mouse.unwrap_or([old.x, old.y]);
        let over = seen && on_sprite(world, e, [x, y], on_screen);
        *world.get_mut::<Pointer>(e).expect("listed") = Pointer { x, y, seen, over };
    }
    for e in sticks {
        *world.get_mut::<Sticks>(e).expect("listed") = Sticks {
            left_x,
            left_y,
            right_x,
            right_y,
        };
    }
}

/// Whether a point is on an entity's sprite, however it is turned.
fn on_sprite(world: &World, e: crate::Entity, at: [f32; 2], screen: Option<OnScreen>) -> bool {
    let Some(s) = world
        .get::<Sprite>(e)
        .filter(|_| crate::ui::on_page(world, e))
    else {
        return false;
    };
    let (middle, at) = match (world.get::<Anchor>(e), world.get::<Position>(e), screen) {
        (Some(a), _, Some(on)) => {
            let size = [s.w.abs(), s.h.abs()];
            (a.place(world.get::<Margin>(e), size, on.size), on.at)
        }
        (None, Some(p), _) => ([p.x, p.y], at),
        _ => return false,
    };
    let (dx, dy) = (at[0] - middle[0], at[1] - middle[1]);
    let turned = world.get::<Angle>(e).map_or(0.0, |a| a.0);
    let (sin, cos) = (math::sin(turned), math::cos(turned));
    let (x, y) = (dx * cos + dy * sin, dy * cos - dx * sin);
    x.abs() * 2.0 <= s.w.abs() && y.abs() * 2.0 <= s.h.abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Registry, find, load, save_game};

    fn frame(w: &mut World, actions: &[&str]) {
        w.set_actions(actions.iter().map(|s| s.to_string()).collect());
        crate::input::update(w);
        aim(w);
    }

    const SCENE: &str = "noir-scene 1\n[game]\nPointer\nSticks\n\
        [card]\nPosition x=50 y=50\nSprite w=20 h=4\nPointer\n\
        [turned]\nPosition x=50 y=50\nSprite w=20 h=4\nAngle deg=90\nPointer\n";

    #[test]
    fn it_follows_the_mouse_and_the_sticks() {
        let mut s = load(SCENE, &Registry::new(), 0).unwrap();
        let w = &mut s.world;
        let [game, card, turned] = ["game", "card", "turned"].map(|id| find(w, id).unwrap());
        let read = |w: &World, e| *w.get::<Pointer>(e).unwrap();
        frame(w, &[]);
        assert_eq!(read(w, game), Pointer::default());
        frame(w, &["pointer:58,51", "stick:right:-0.5,1"]);
        assert_eq!((read(w, game).x, read(w, game).y), (58.0, 51.0));
        assert!(
            read(w, game).seen && !read(w, game).over,
            "it has no sprite"
        );
        assert!(read(w, card).over && !read(w, turned).over);
        let sticks = *w.get::<Sticks>(game).unwrap();
        assert_eq!(
            (sticks.right_x, sticks.right_y, sticks.left_x),
            (-0.5, 1.0, 0.0)
        );
        frame(w, &["pointer:51,42"]);
        assert!(!read(w, card).over && read(w, turned).over);
        // It comes under the mouse without the mouse moving.
        w.get_mut::<Position>(card).unwrap().y = 42.0;
        frame(w, &[]);
        assert!(read(w, card).over);
    }

    #[test]
    fn a_save_keeps_where_the_mouse_was() {
        let registry = Registry::new();
        let mut s = load(SCENE, &registry, 0).unwrap();
        frame(&mut s.world, &["pointer:58,51"]);
        let mut again = load(&save_game(&s, &registry), &registry, 0).unwrap();
        frame(&mut s.world, &[]);
        frame(&mut again.world, &[]);
        assert_eq!(s.world.state_hash(), again.world.state_hash());
    }
}
