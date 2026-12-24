//! What `Touches` says.

use noir_core::World;
use noir_core::components::Velocity;
use noir_core::scene::{self, Registry, Scene};
use noir_physics::scene_schedule;
use noir_physics::touches::{Touches, check, pairs};

fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}

fn load(text: &str) -> Scene {
    scene::load(&format!("noir-scene 1\n{text}"), &registry(), 0).unwrap()
}

fn touches(w: &World, id: &str) -> Touches {
    *w.get(scene::find(w, id).unwrap()).unwrap()
}

fn who(w: &World, id: &str) -> Option<String> {
    let e = touches(w, id).thing?;
    Some(w.get::<noir_core::components::Name>(e)?.0.clone())
}

const ROOM: &str = "[floor]\nPosition x=50 y=50\nBody kind=fixed\nCollider w=100 h=10\nTouches\n\
    [wall]\nPosition x=95 y=20\nBody kind=fixed\nCollider w=10 h=50\n\
    [hero]\nPosition x=70 y=40\nVelocity\nBody fixed_rotation=true\nCollider w=6 h=6 friction=0\nTouches\n\
    [coin]\nPosition x=80 y=42\nBody kind=fixed\nCollider shape=ball r=2 sensor=true\nTouches\n";

#[test]
fn it_says_who_and_on_which_side() {
    let mut s = load(ROOM);
    let schedule = scene_schedule();
    assert_eq!(touches(&s.world, "hero"), Touches::default());
    let (mut began, mut starts, mut ends) = (false, 0, 0);
    let hero = scene::find(&s.world, "hero").unwrap();
    for _ in 0..90 {
        s.world.get_mut::<Velocity>(hero).unwrap().x = 30.0;
        schedule.run_frame(&mut s.world);
        let c = touches(&s.world, "coin");
        assert!(
            !c.left && !c.right && !c.above && !c.below,
            "a sensor has no sides"
        );
        if c.started {
            assert_eq!(
                (who(&s.world, "coin").as_deref(), c.count),
                (Some("hero"), 1)
            );
            began = true;
        }
        starts += u32::from(c.started);
        ends += u32::from(c.ended);
        assert_eq!(c.thing.is_some(), began && ends == 0);
    }
    assert_eq!((starts, ends), (1, 1));
    let h = touches(&s.world, "hero");
    assert!(h.below && h.right && !h.left && !h.above, "{h:?}");
    assert_eq!(
        (h.count, who(&s.world, "hero").as_deref()),
        (2, Some("wall"))
    );
    assert!(touches(&s.world, "floor").above);

    // Whatever it touched is gone.
    let wall = scene::find(&s.world, "wall").unwrap();
    s.world.despawn(wall);
    schedule.run_frame(&mut s.world);
    let h = touches(&s.world, "hero");
    assert!(h.ended && !h.right && h.count == 1, "{h:?}");
    assert_eq!(who(&s.world, "hero").as_deref(), Some("floor"));
}

#[test]
fn a_save_keeps_it() {
    let mut s = load(ROOM);
    let schedule = scene_schedule();
    schedule.run_frames(&mut s.world, 30);
    assert!(touches(&s.world, "hero").below);
    let saved = scene::save_game(&s, &registry());
    let mut again = scene::load(&saved, &registry(), 0).unwrap();
    assert_eq!(s.world.state_hash(), again.world.state_hash());
    for _ in 0..30 {
        schedule.run_frame(&mut s.world);
        schedule.run_frame(&mut again.world);
        assert_eq!(s.world.state_hash(), again.world.state_hash());
    }
}

#[test]
fn it_works_in_3d() {
    let mut s = load(
        "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=10 h=1 d=10\n\
         [box]\nTransform y=1\nBody\nCollider3d w=1 h=1 d=1\nTouches\n\
         [ring]\nTransform y=0.6\nBody kind=fixed\nCollider3d shape=ball r=0.3 sensor=true\nTouches\n",
    );
    scene_schedule().run_frames(&mut s.world, 60);
    let b = touches(&s.world, "box");
    assert!(b.below && !b.above && !b.left && !b.right, "{b:?}");
    assert_eq!(b.count, 2);
    assert_eq!(who(&s.world, "ring").as_deref(), Some("box"));
}

#[test]
fn it_says_what_is_missing() {
    let e = check(&load("[a]\nPosition\nTouches\nCollider w=1 h=1\n").world).unwrap_err();
    assert!(e.contains("[a]") && e.contains("`Body`"), "{e}");
    let e = check(&load("[a]\nPosition\nTouches\nBody\n").world).unwrap_err();
    assert!(e.contains("`Collider`"), "{e}");
    check(&load(ROOM).world).unwrap();
    let text = "noir-scene 1\n[a]\nTouches thing=b\n";
    let e = scene::load(text, &registry(), 0).err().unwrap().to_string();
    assert!(e.contains("leave it out"), "{e}");
}

/// Rules ask at the start of a frame, which is before the physics had a turn after loading.
#[test]
fn pairs_are_the_same_after_a_saved_game() {
    let mut s = load(ROOM);
    let schedule = scene_schedule();
    let hero = scene::find(&s.world, "hero").unwrap();
    let mut most = 0;
    for frame in 0..90 {
        s.world.get_mut::<Velocity>(hero).unwrap().x = 30.0;
        schedule.run_frame(&mut s.world);
        let now = pairs(&s.world);
        assert!(now.chunks(2).is_sorted() && now.chunks(2).all(|p| p[0] < p[1]));
        assert_eq!(
            now.contains(&hero.id()),
            touches(&s.world, "hero").count > 0
        );
        most = most.max(now.len());
        let loaded = scene::load(&scene::save_game(&s, &registry()), &registry(), 0).unwrap();
        assert_eq!(pairs(&loaded.world), now, "frame {frame}");
    }
    assert!(most >= 4, "the floor and the coin at once");
}
