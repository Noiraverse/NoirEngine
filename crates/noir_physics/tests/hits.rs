//! What `Touches.hit` says.

use noir_core::World;
use noir_core::components::Velocity;
use noir_core::scene::{self, Registry, Scene};
use noir_core::tilemap::Tilemap;
use noir_physics::scene_schedule;
use noir_physics::touches::Touches;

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

/// Every hit of `id` in some frames. It is only there in frames in which a touch began.
fn hits(s: &mut Scene, id: &str, frames: u32) -> Vec<f32> {
    let schedule = scene_schedule();
    let mut all = Vec::new();
    for _ in 0..frames {
        schedule.run_frame(&mut s.world);
        let t = touches(&s.world, id);
        assert!(t.started || t.hit == 0.0, "{t:?}");
        if t.started {
            all.push(t.hit);
        }
    }
    all
}

fn near(a: f32, b: f32, by: f32) {
    assert!((a - b).abs() <= by, "{a} should be about {b}");
}

/// How fast something is after a fall of `way`, and what a frame of that fall adds.
fn fall(g: f32, way: f32) -> (f32, f32) {
    ((2.0 * g * way).sqrt(), g / 60.0)
}

#[test]
fn a_longer_fall_hits_harder() {
    for bounce in [0.0, 0.8] {
        for way in [2.0, 20.0, 100.0, 400.0] {
            let y = 500.0 - 5.0 - 4.0 - way;
            let mut s = load(&format!(
                "gravity 0 600\n[floor]\nPosition y=500\nBody kind=fixed\nCollider w=100 h=10\nTouches\n\
                 [box]\nPosition y={y}\nBody fixed_rotation=true\nCollider w=8 h=8 restitution={bounce}\nTouches\n"
            ));
            let hit = hits(&mut s, "box", 90)[0];
            let (speed, frame) = fall(600.0, way);
            near(hit, speed, 1.5 * frame);
        }
    }
}

#[test]
fn in_3d_too() {
    for way in [0.5, 2.0, 10.0] {
        let y = 0.5 + way;
        let mut s = load(&format!(
            "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=10 h=1 d=10\n\
             [box]\nTransform y={y}\nBody\nCollider3d w=1 h=1 d=1\nTouches\n"
        ));
        let hit = hits(&mut s, "box", 120)[0];
        let (speed, frame) = fall(9.81, way);
        near(hit, speed, 1.5 * frame);
    }
}

/// Only the way toward the other thing counts, and both say the same.
#[test]
fn it_is_the_speed_between_the_two() {
    let two = |a: f32, b: f32, up: f32| {
        let mut s = load(&format!(
            "gravity 0 0\n[a]\nPosition x=0\nVelocity x={a} y={up}\nBody fixed_rotation=true\nCollider w=8 h=80 friction=0\nTouches\n\
             [b]\nPosition x=40\nVelocity x={b}\nBody fixed_rotation=true\nCollider w=8 h=80 friction=0\nTouches\n"
        ));
        let schedule = scene_schedule();
        for _ in 0..120 {
            schedule.run_frame(&mut s.world);
            let (a, b) = (touches(&s.world, "a"), touches(&s.world, "b"));
            assert_eq!(a.hit, b.hit);
            if a.started {
                return a.hit;
            }
        }
        panic!("they never met");
    };
    near(two(60.0, 0.0, 0.0), 60.0, 0.1);
    near(two(60.0, -40.0, 0.0), 100.0, 0.1);
    near(two(60.0, 20.0, 0.0), 40.0, 0.1);
    near(two(60.0, 0.0, 30.0), 60.0, 0.1);
}

/// What is moved by hand has no speed before the step, and the solver doesn't stop it.
#[test]
fn a_thing_that_is_moved_by_hand_hits_too() {
    let mut s = load(
        "gravity 0 0\n[ram]\nPosition x=0\nVelocity x=90\nBody kind=kinematic\nCollider w=8 h=20\nTouches\n\
         [box]\nPosition x=40\nBody\nCollider w=8 h=8\nTouches\n",
    );
    near(hits(&mut s, "box", 60)[0], 90.0, 0.1);
}

#[test]
fn a_sensor_says_how_fast_something_came() {
    let mut s = load(
        "gravity 0 0\n[gate]\nPosition x=40\nBody kind=fixed\nCollider w=4 h=40 sensor=true\nTouches\n\
         [car]\nPosition x=0\nVelocity x=50\nBody\nCollider w=8 h=8\n",
    );
    let all = hits(&mut s, "gate", 90);
    assert_eq!(all.len(), 1);
    near(all[0], 50.0, 0.1);
}

/// A bar that tips over a post hits the ground with its end, which is faster than its middle.
#[test]
fn turning_counts() {
    let mut s = load(
        "gravity 0 600\n[post]\nPosition x=0 y=0\nBody kind=fixed\nCollider w=4 h=40\n\
         [ground]\nPosition x=0 y=25\nBody kind=fixed\nCollider w=200 h=10\nTouches\n\
         [bar]\nPosition x=8 y=-22\nBody\nCollider w=60 h=4\n",
    );
    let schedule = scene_schedule();
    for _ in 0..200 {
        let bar = scene::find(&s.world, "bar").unwrap();
        let v = *s
            .world
            .get::<Velocity>(bar)
            .unwrap_or(&Velocity { x: 0.0, y: 0.0 });
        schedule.run_frame(&mut s.world);
        let t = touches(&s.world, "ground");
        if t.started {
            assert!(t.hit > v.y * 1.2 && t.hit > 50.0, "{t:?} {v:?}");
            return;
        }
    }
    panic!("it never fell");
}

#[test]
fn a_map_is_hit_like_a_floor() {
    let mut s = load(
        "gravity 0 600\n[map]\nPosition\nTilemap file=m.txt solid=\"#\"\nBody kind=fixed\nTouches\n\
         [hero]\nPosition x=32 y=4\nBody fixed_rotation=true\nCollider w=8 h=8\nTouches\n",
    );
    let map = scene::find(&s.world, "map").unwrap();
    let rows = "........\n".repeat(10) + "########\n";
    s.world.get_mut::<Tilemap>(map).unwrap().fill(&rows);
    let (speed, frame) = fall(600.0, 72.0);
    near(hits(&mut s, "hero", 90)[0], speed, 1.5 * frame);
}

/// A map is one thing, so a hero at its wall doesn't start to touch it when it lands. It is still hit.
/// Walking from one part of the floor to the next isn't.
#[test]
fn a_fall_along_the_wall_of_a_map_hits_its_floor() {
    let mut s = load(
        "gravity 0 600\n[map]\nPosition\nTilemap file=m.txt solid=\"#\"\nBody kind=fixed\n\
         [hero]\nPosition x=13 y=10\nVelocity x=-40\nBody fixed_rotation=true\nCollider w=8 h=8 friction=0\nTouches\n",
    );
    let map = scene::find(&s.world, "map").unwrap();
    let rows = "#.........\n".repeat(10) + "#########.\n....######\n";
    s.world.get_mut::<Tilemap>(map).unwrap().fill(&rows);
    let hero = scene::find(&s.world, "hero").unwrap();
    let schedule = scene_schedule();
    let mut all = Vec::new();
    for frame in 0..400 {
        // To the wall, and after the landing along the floor and down a step.
        let x = if frame < 90 { -40.0 } else { 20.0 };
        s.world.get_mut::<Velocity>(hero).unwrap().x = x;
        schedule.run_frame(&mut s.world);
        let hit = touches(&s.world, "hero").hit;
        if hit != 0.0 {
            all.push(hit);
        }
    }
    let (speed, frame) = fall(600.0, 80.0 - 14.0);
    let (step, _) = fall(600.0, 8.0);
    assert_eq!(all.len(), 3, "the wall, the floor and the step: {all:?}");
    near(all[0], 40.0, 0.1);
    near(all[1], speed, 1.5 * frame);
    near(all[2], step, 1.5 * frame);
}

/// In a pause, nothing hits, also right after a frame with a hit.
#[test]
fn a_pause_has_no_hits() {
    let mut s = load(
        "gravity 0 600\n[floor]\nPosition y=100\nBody kind=fixed\nCollider w=100 h=10\n\
         [ball]\nPosition y=60\nBody\nCollider shape=ball r=4\nTouches\n[clock]\nTime\n",
    );
    let schedule = scene_schedule();
    while touches(&s.world, "ball").hit == 0.0 {
        schedule.run_frame(&mut s.world);
    }
    let clock = scene::find(&s.world, "clock").unwrap();
    s.world
        .get_mut::<noir_core::time::Time>(clock)
        .unwrap()
        .speed = 0.0;
    schedule.run_frame(&mut s.world);
    schedule.run_frame(&mut s.world);
    assert_eq!(touches(&s.world, "ball").hit, 0.0);
}

/// A frame without a hit prints as it did, so hashes of other games stay.
#[test]
fn it_only_shows_when_there_is_one() {
    let t = Touches::default();
    assert!(!format!("{t:?}").contains("hit"));
    let t = Touches { hit: 2.5, ..t };
    assert!(format!("{t:?}").ends_with("right: false, hit: 2.5 }"));
}

#[test]
fn a_game_saved_in_that_frame_goes_on_the_same() {
    let mut s = load(
        "gravity 0 600\n[floor]\nPosition y=100\nBody kind=fixed\nCollider w=100 h=10\n\
         [ball]\nPosition y=20\nBody\nCollider shape=ball r=4 restitution=0.7\nTouches\n",
    );
    let schedule = scene_schedule();
    while touches(&s.world, "ball").hit == 0.0 {
        schedule.run_frame(&mut s.world);
    }
    let saved = scene::save_game(&s, &registry());
    let mut again = scene::load(&saved, &registry(), 0).unwrap();
    for _ in 0..120 {
        assert_eq!(s.world.state_hash(), again.world.state_hash());
        schedule.run_frame(&mut s.world);
        schedule.run_frame(&mut again.world);
    }
    // One from before `hit`.
    let old: String = saved.replace(" hit=0", "");
    let from = old.find(" hit=").unwrap();
    let to = from + 1 + old[from + 1..].find([' ', '\n']).unwrap();
    let old = format!("{}{}", &old[..from], &old[to..]);
    let old = scene::load(&old, &registry(), 0).unwrap();
    assert_eq!(touches(&old.world, "ball").hit, 0.0);
}
