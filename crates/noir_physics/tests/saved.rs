//! What goes from one run of a game to the next.

use noir_core::audio::Volumes;
use noir_core::components::{Position, Text};
use noir_core::levels::{SceneFiles, change_scene};
use noir_core::scene::{self, Registry, find};
use noir_core::{Schedule, World};
use noir_physics::arcade::Counter;
use noir_physics::saved::Store;

noir_core::scene_component! {
    struct Trophies { gold: u32 = 0, name: String = "", part: f32 = 0.5 }
}

const GAME: &str = "noir-scene 1
[best]
Position x=5 y=6
Text text=\"BEST 0\"
Counter label=\"BEST \"
Saved
[me]
Position x=1 y=1
Trophies gold=1
Volumes
Saved
[other]
Trophies gold=1
";

fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r.register::<Trophies>();
    r
}

fn start(saved: Option<&str>) -> (World, Schedule) {
    let mut w = scene::load(GAME, &registry(), 0).unwrap().world;
    w.insert_resource(SceneFiles::new(registry(), |_| Ok(GAME.into())));
    if let Some(text) = saved {
        w.insert_resource(Store::read(text.lines()).unwrap());
    }
    (w, noir_physics::scene_schedule())
}

fn trophies(w: &World, id: &str) -> Trophies {
    w.get::<Trophies>(find(w, id).unwrap()).unwrap().clone()
}

#[test]
fn the_next_run_goes_on_with_what_was_saved() {
    let (mut w, schedule) = start(None);
    schedule.run_frame(&mut w);
    let first = w.resource::<Store>().unwrap().changes;
    schedule.run_frame(&mut w);
    assert_eq!(w.resource::<Store>().unwrap().changes, first, "no news");
    let me = find(&w, "me").unwrap();
    let mine = Trophies {
        gold: 7,
        name: "a \"b\"\n c\\".into(),
        part: 0.1,
    };
    w.insert(me, mine.clone());
    w.insert(me, Position { x: 99.0, y: 99.0 });
    w.get_mut::<Volumes>(me).unwrap().music = 0.25;
    w.insert(find(&w, "other").unwrap(), mine.clone());
    noir_physics::arcade::set_count(&mut w, "best", 16_777_217u32);
    schedule.run_frame(&mut w);
    let text = w.resource::<Store>().unwrap().text();

    let (mut w, schedule) = start(Some(&text));
    schedule.run_frame(&mut w);
    assert_eq!(trophies(&w, "me"), mine);
    assert_eq!(trophies(&w, "other").gold, 1, "it has no Saved");
    let get = |id| find(&w, id).unwrap();
    assert_eq!(w.get::<Position>(get("me")).unwrap().x, 1.0);
    assert_eq!(w.get::<Volumes>(get("me")).unwrap().music, 0.25);
    assert_eq!(w.get::<Text>(get("best")).unwrap().text, "BEST 16777217");
    let best = w.get::<Counter>(get("best")).unwrap();
    assert_eq!(best.value.to_string(), "16777217");
    assert_eq!(w.resource::<Store>().unwrap().text(), text);

    // The level starts again, and what is saved doesn't.
    change_scene(&mut w, "main.scene").unwrap();
    w.apply_deferred();
    assert_eq!(trophies(&w, "me").gold, 1);
    schedule.run_frame(&mut w);
    assert_eq!(trophies(&w, "me"), mine);
}

#[test]
fn a_saved_game_has_it_too() {
    let (mut w, schedule) = start(Some("best Counter value=12"));
    schedule.run_frame(&mut w);
    let mut s = scene::load(GAME, &registry(), 0).unwrap();
    s.world = w;
    let text = scene::save_game(&s, &registry());
    let mut again = scene::load(&text, &registry(), 0).unwrap().world;
    again.insert_resource(SceneFiles::new(registry(), |_| Err("none".into())));
    for _ in 0..3 {
        schedule.run_frame(&mut again);
        schedule.run_frame(&mut s.world);
    }
    assert_eq!(again.state_hash(), s.world.state_hash());
    let lines = |w: &World| w.resource::<Store>().unwrap().lines();
    assert_eq!(lines(&again), lines(&s.world));
}

#[test]
fn what_no_longer_fits_is_left_out() {
    let old = "best Counter value=lots gone=1\nme Trophies gold=many part=2 old=3\nme Gone a=1\nnobody Trophies gold=3";
    let (mut w, schedule) = start(Some(old));
    schedule.run_frame(&mut w);
    let t = trophies(&w, "me");
    assert_eq!((t.gold, t.part), (1, 2.0));
    // NaN would spread through the game, but it can be a name.
    let (mut w, schedule) = start(Some(
        "best Counter value=inf\nme Trophies part=NaN name=NaN",
    ));
    schedule.run_frame(&mut w);
    let t = trophies(&w, "me");
    assert_eq!((t.part.is_finite(), &*t.name), (true, "NaN"));
    let best = w.get::<Counter>(find(&w, "best").unwrap()).unwrap();
    assert_ne!(best.value.to_string(), "inf");

    let (mut w, schedule) = start(Some(old));
    schedule.run_frame(&mut w);
    // It stays in the file, for a level that isn't loaded now.
    let text = w.resource::<Store>().unwrap().text();
    assert!(text.contains("nobody Trophies gold=3"), "{text}");
    assert!(Store::read(["best"]).unwrap_err().contains("field=value"));
    let bare = scene::load("noir-scene 1\n[a]\nPosition\nSaved\n", &registry(), 0).unwrap();
    let m = noir_physics::saved::check(&bare.world, &registry()).unwrap_err();
    assert!(m.contains("[a]: `Saved` has nothing to save"), "{m}");
}
