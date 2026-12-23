//! Tweens on physics bodies.

use noir_core::World;
use noir_core::components::{Position, Velocity};
use noir_core::scene::{self, Registry, find};
use noir_core::tween::Tween;

fn load(text: &str) -> World {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    scene::load(text, &r, 0).unwrap().world
}

const LIFT: &str = "noir-scene 1
[lift]
Position x=100 y=100
Velocity
Body kind=kinematic
Collider w=60 h=8
Tween x=80 y=-40 seconds=1.5 back=true repeat=true
[box]
Position x=100 y=91
Body
Collider w=8 h=8 friction=1
";

#[test]
fn a_platform_carries_what_stands_on_it() {
    let mut w = load(LIFT);
    noir_physics::tweens::check(&w).unwrap();
    let schedule = noir_physics::scene_schedule();
    let at = |w: &World, id| *w.get::<Position>(find(w, id).unwrap()).unwrap();
    for frame in 1..=1800 {
        schedule.run_frame(&mut w);
        let (lift, thing) = (at(&w, "lift"), at(&w, "box"));
        let above = lift.y - thing.y;
        assert!((above - 8.0).abs() < 1.5, "frame {frame}: {above}");
        assert!((lift.x - thing.x).abs() < 6.0, "frame {frame}: {thing:?}");
        if frame % 180 == 90 {
            assert!((lift.x - 180.0).abs() < 0.01 && (lift.y - 60.0).abs() < 0.01);
        }
        if frame % 180 == 0 {
            assert!((lift.x - 100.0).abs() < 0.01 && (lift.y - 100.0).abs() < 0.01);
        }
    }
    // Turned off half way, it stands still.
    for _ in 0..30 {
        schedule.run_frame(&mut w);
    }
    let lift = find(&w, "lift").unwrap();
    w.get_mut::<Tween>(lift).unwrap().on = false;
    schedule.run_frame(&mut w);
    let stopped = at(&w, "lift");
    schedule.run_frame(&mut w);
    assert_eq!(at(&w, "lift"), stopped);
    assert_eq!(w.get::<Velocity>(lift), Some(&Velocity { x: 0.0, y: 0.0 }));
}

#[test]
fn a_tween_that_cannot_work_is_a_mistake() {
    let says = |from: &str, to: &str| {
        noir_physics::tweens::check(&load(&LIFT.replace(from, to))).unwrap_err()
    };
    assert!(says("Velocity\n", "").contains("[lift]: a `Tween` that moves a `Body` needs"));
    assert!(says(" kind=kinematic", "").contains("Use `Body kind=kinematic`"));
    assert!(
        says("Velocity\n", "Velocity\nAlways\n").contains("[lift]: `Always` doesn't work with")
    );
    let alone = load("noir-scene 1\n[a]\nTween x=5\n");
    let m = noir_physics::tweens::check(&alone).unwrap_err();
    assert!(m.contains("[a]: `Tween` needs a `Position`"), "{m}");
}
