//! Rules compiled into a game. A file of its own, since they are set once
//! for the whole program.

use noir_core::components::Position;
use noir_core::fields::schema;
use noir_core::input::Quit;
use noir_core::rules::{self, Compiled};
use noir_core::scene::{Registry, load};
use noir_core::{Schedule, World};

fn move_all(w: &mut World, by: f32) {
    for e in w.entities_with::<Position>() {
        w.get_mut::<Position>(e).unwrap().x += by;
    }
}

#[test]
fn compiled_rules_run_in_their_places_and_stop_at_a_mistake() {
    rules::set(Compiled {
        declare: |r| r.declare("Hp", schema("now=5")).map(|_| ()),
        open: |_| Ok(()),
        start: |w| {
            move_all(w, 100.0);
            Ok(())
        },
        tick: |w| {
            move_all(w, 1.0);
            Ok(())
        },
        late: |w| match w.frame() {
            2 => Err("main.na:3:5: too far.".into()),
            _ => Ok(()),
        },
    });
    let mut registry = Registry::new();
    rules::declare(&mut registry).unwrap();
    let scene = "noir-scene 1\n[a]\nPosition x=0 y=0\nHp now=3\n";
    let mut w = load(scene, &registry, 1).unwrap().world;
    let mut schedule = Schedule::new();
    schedule.add_system("start", rules::start);
    schedule.add_system("tick", rules::tick);
    schedule.add_system("late", rules::late);
    for _ in 0..2 {
        schedule.run_frame(&mut w);
    }
    assert_eq!(rules::error(&w), None);
    rules::quit_on_error(&mut w);
    for _ in 0..3 {
        schedule.run_frame(&mut w);
    }
    assert_eq!(rules::error(&w), Some("main.na:3:5: too far."));
    assert!(w.resource::<Quit>().is_some());
    // The start once, and a tick in each of the 3 frames before it stopped.
    let a = noir_core::scene::find(&w, "a").unwrap();
    assert_eq!(w.get::<Position>(a).unwrap().x, 103.0);
}
