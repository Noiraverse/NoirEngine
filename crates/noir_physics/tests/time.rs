//! A pause and slow motion.

use noir_core::components::{Position, Velocity};
use noir_core::scene::{self, Registry, find};
use noir_core::time::Time;
use noir_core::tween::Timer;
use noir_core::{Entity, World};
use noir_physics::Contacts;

const GAME: &str = "noir-scene 1
[game]
Time
[ground]
Position x=0 y=100
Body kind=fixed
Collider w=400 h=10
[ball]
Position x=0 y=0
Velocity x=20
Body
Collider shape=ball r=4 restitution=0.6
[shot]
Position x=0 y=0
Velocity x=60
[lift]
Position x=100 y=50
Velocity
Body kind=kinematic
Collider w=20 h=4
Tween x=30 y=-10 seconds=1
[clock]
Timer seconds=1
[menu]
Position x=0 y=0
Tween x=50 seconds=0.5
Always
[cursor]
Position x=0 y=0
Velocity x=60
Always
";

fn load() -> World {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    scene::load(GAME, &r, 0).unwrap().world
}

fn id(w: &World, name: &str) -> Entity {
    find(w, name).unwrap()
}

fn at(w: &World, name: &str) -> [f32; 2] {
    let p = w.get::<Position>(id(w, name)).unwrap();
    [p.x, p.y]
}

fn speed(w: &mut World, speed: f32) {
    let game = id(w, "game");
    w.get_mut::<Time>(game).unwrap().speed = speed;
}

#[test]
fn a_pause_changes_nothing_later() {
    let schedule = noir_physics::scene_schedule();
    let (mut straight, mut paused) = (load(), load());
    for frame in 0..240 {
        schedule.run_frame(&mut straight);
        if frame % 40 == 25 {
            speed(&mut paused, 0.0);
            let still = ["ball", "shot", "lift"];
            let before = still.map(|n| at(&paused, n));
            for _ in 0..33 {
                schedule.run_frame(&mut paused);
                assert!(paused.resource::<Contacts>().unwrap().0.is_empty());
            }
            assert_eq!(still.map(|n| at(&paused, n)), before);
            speed(&mut paused, 1.0);
        }
        schedule.run_frame(&mut paused);
        for name in ["ball", "shot", "lift"] {
            assert_eq!(at(&paused, name), at(&straight, name), "{name} in {frame}");
        }
        let done = |w: &World| w.get::<Timer>(id(w, "clock")).unwrap().done;
        assert_eq!(done(&paused), done(&straight));
    }
    // What is `Always` went on in the meantime.
    assert_eq!(at(&paused, "menu"), [50.0, 0.0]);
    assert!((at(&paused, "cursor")[0] - (240.0 + 6.0 * 33.0)).abs() < 0.01);
}

#[test]
fn slow_motion_goes_the_same_way() {
    let schedule = noir_physics::scene_schedule();
    let (mut normal, mut slow) = (load(), load());
    speed(&mut slow, 0.25);
    for _ in 0..60 {
        schedule.run_frame(&mut normal);
        for _ in 0..4 {
            schedule.run_frame(&mut slow);
        }
        for name in ["ball", "shot", "lift"] {
            let ([ax, ay], [bx, by]) = (at(&normal, name), at(&slow, name));
            let far = (ax - bx).hypot(ay - by);
            assert!(far < 6.0, "{name}: {far}");
        }
    }
    assert!((at(&slow, "lift")[0] - 130.0).abs() < 0.01);
    assert!(slow.get::<Timer>(id(&slow, "clock")).unwrap().done);
    // Its speed is what it was, only time goes slower.
    let v = |w: &World| w.get::<Velocity>(id(w, "shot")).unwrap().x;
    assert_eq!(v(&slow), 60.0);
}
