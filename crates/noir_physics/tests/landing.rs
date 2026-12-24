//! A character that falls on something lighter stays on it, and nothing else changes by that.

use noir_core::World;
use noir_core::components::*;
use noir_core::scene::{self, Registry, find};
use noir_core::space::Transform;
use noir_physics::scene_schedule;

fn load(t: &str) -> World {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    scene::load(&format!("noir-scene 1\n{t}"), &r, 0)
        .unwrap()
        .world
}
fn y(w: &World, n: &str) -> f32 {
    w.get::<Position>(find(w, n).unwrap()).unwrap().y
}
fn speed<'a>(w: &'a mut World, n: &str) -> &'a mut Velocity {
    let e = find(w, n).unwrap();
    w.get_mut(e).unwrap()
}

const FLOOR: &str =
    "gravity 0 700\n[floor]\nPosition x=100 y=170\nBody kind=fixed\nCollider w=400 h=20\n";

fn thing(id: &str, y: f32, size: &str, body: &str) -> String {
    format!("[{id}]\nPosition x=100 y={y}\nVelocity\nBody {body}\nCollider {size}\n")
}

/// How far `hero` rises again after it came down to `rest`, and where it ends.
fn rises(w: &mut World, rest: f32, frames: u64) -> (f32, f32) {
    let (mut landed, mut top) = (false, f32::MAX);
    for _ in 0..frames {
        scene_schedule().run_frames(w, 1);
        landed |= y(w, "hero") >= rest;
        if landed {
            top = top.min(y(w, "hero"));
        }
    }
    assert!(landed);
    (rest - top, y(w, "hero") - rest)
}

#[test]
fn a_hero_stays_on_a_lighter_thing() {
    for density in [1, 2, 5, 20] {
        for fall in [30.0, 86.0, 140.0] {
            for slime in ["fixed_rotation=true", ""] {
                let hero = format!("w=8 h=12 friction=0 density={density}");
                let mut w = load(
                    &(FLOOR.to_string()
                        + &thing("slime", 156.0, "w=20 h=8", slime)
                        + &thing("hero", 146.0 - fall, &hero, "fixed_rotation=true")),
                );
                let (up, end) = rises(&mut w, 146.0, 120);
                let what = format!("density {density}, from {fall}, {slime}: {up} {end}");
                assert!(up < 1.0 && end.abs() < 1.0, "{what}");
            }
        }
    }
}

#[test]
fn a_hero_stays_on_a_pile_of_crates() {
    let mut t = FLOOR.to_string();
    for i in 0..3 {
        t += &thing(&format!("c{i}"), 155.0 - 10.0 * i as f32, "w=10 h=10", "");
    }
    let hero = thing(
        "hero",
        30.0,
        "w=8 h=12 friction=0 density=5",
        "fixed_rotation=true",
    );
    let (up, end) = rises(&mut load(&(t + &hero)), 124.0, 120);
    assert!(up < 5.0 && end.abs() < 1.0, "{up} {end}");
}

#[test]
fn a_hero_stays_on_a_lighter_thing_in_3d() {
    let mut w = load(
        "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=20 h=1 d=20\n\
         [slime]\nTransform y=0.25\nBody fixed_rotation=true\nCollider3d w=1 h=0.5 d=1\n\
         [hero]\nTransform y=5\nVelocity3d\nBody fixed_rotation=true\nCollider3d w=0.6 h=1.8 d=0.6 density=5\n",
    );
    let hero = find(&w, "hero").unwrap();
    let (mut landed, mut top) = (false, 0.0_f32);
    for _ in 0..180 {
        scene_schedule().run_frames(&mut w, 1);
        let y = w.get::<Transform>(hero).unwrap().y;
        landed |= y < 1.41;
        if landed {
            top = top.max(y);
        }
    }
    assert!(landed && top < 1.5, "{top}");
}

#[test]
fn what_bounces_still_does() {
    // A trampoline that can move, and a ball that can't turn.
    for (hero, under) in [("", " restitution=1"), (" restitution=1", "")] {
        let mut w = load(
            &(FLOOR.to_string()
                + &thing("slime", 156.0, &format!("w=20 h=8 density=20{under}"), "")
                + &thing(
                    "hero",
                    60.0,
                    &format!("shape=ball r=4{hero}"),
                    "fixed_rotation=true",
                )),
        );
        let (up, _) = rises(&mut w, 147.0, 60);
        assert!(up > 50.0, "{up}");
    }
}

#[test]
fn a_hero_can_jump_off_and_be_lifted() {
    let two = |kind: &str| {
        FLOOR.to_string()
            + &thing("slime", 156.0, "w=20 h=8", kind)
            + &thing(
                "hero",
                146.0,
                "w=8 h=12 friction=0 density=5",
                "fixed_rotation=true",
            )
    };
    let mut w = load(&two("fixed_rotation=true"));
    scene_schedule().run_frames(&mut w, 30);
    speed(&mut w, "hero").y = -300.0;
    scene_schedule().run_frames(&mut w, 10);
    assert!(y(&w, "hero") < 110.0, "a jump goes on: {}", y(&w, "hero"));

    // What it stands on jumps, or is a lift with a crate on it.
    let mut w = load(&two("fixed_rotation=true"));
    scene_schedule().run_frames(&mut w, 30);
    speed(&mut w, "slime").y = -900.0;
    scene_schedule().run_frames(&mut w, 6);
    assert!(y(&w, "hero") < 142.0, "{}", y(&w, "hero"));

    let lift =
        "[lift]\nPosition x=100 y=150\nVelocity y=-60\nBody kind=kinematic\nCollider w=80 h=6\n";
    let mut w = load(
        &(FLOOR.to_string()
            + lift
            + &thing("crate", 142.0, "w=10 h=10", "")
            + &thing("hero", 131.0, "w=8 h=12 density=5", "fixed_rotation=true")),
    );
    for frame in 1..=90 {
        scene_schedule().run_frames(&mut w, 1);
        let above = y(&w, "lift") - y(&w, "hero");
        assert!((18.0..20.0).contains(&above), "frame {frame}: {above}");
    }
}

#[test]
fn a_crate_is_pushed_as_before() {
    let mut w = load(
        &(FLOOR.to_string()
            + "[crate]\nPosition x=120 y=155\nBody\nCollider w=10 h=10\n"
            + &thing(
                "hero",
                154.0,
                "w=8 h=12 friction=0 density=5",
                "fixed_rotation=true",
            )),
    );
    let mut before = 0.0;
    for _ in 0..60 {
        speed(&mut w, "hero").x = 60.0;
        scene_schedule().run_frames(&mut w, 1);
        let x = w.get::<Position>(find(&w, "hero").unwrap()).unwrap().x;
        assert!(x > before, "it never goes back");
        before = x;
    }
    let e = find(&w, "crate").unwrap();
    assert!(w.get::<Position>(e).unwrap().x > 150.0);
}
