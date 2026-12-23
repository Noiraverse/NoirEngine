//! A character on a platform that moves goes where the platform goes, whatever its friction is.

use noir_core::components::*;
use noir_core::scene::{self, Registry, Scene, find};
use noir_core::space::Transform;
use noir_core::tilemap::Tilemap;
use noir_core::{Entity, World};
use noir_physics::scene_schedule;
use noir_physics::space3d::Velocity3d;

fn reg() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}
fn sc(t: &str) -> Scene {
    scene::load(&format!("noir-scene 1\n{t}"), &reg(), 0).unwrap()
}
fn id(w: &World, n: &str) -> Entity {
    find(w, n).unwrap()
}
fn at(w: &World, n: &str) -> [f32; 2] {
    let p = w.get::<Position>(id(w, n)).unwrap();
    [p.x, p.y]
}
fn at3(w: &World, n: &str) -> [f32; 3] {
    let p = w.get::<Transform>(id(w, n)).unwrap();
    [p.x, p.y, p.z]
}
fn speed<'a>(w: &'a mut World, n: &str) -> &'a mut Velocity {
    let e = id(w, n);
    w.get_mut::<Velocity>(e).unwrap()
}
/// Plays `n` frames, each after `rule`.
fn play(w: &mut World, n: u32, mut rule: impl FnMut(&mut World)) {
    let s = scene_schedule();
    for _ in 0..n {
        rule(w);
        s.run_frames(w, 1);
    }
}
fn hero(more: &str) -> String {
    format!(
        "[hero]\nPosition x=80 y=132\nVelocity\nBody fixed_rotation=true\nCollider w=8 h=10 {more}\n"
    )
}
const LIFT: &str = "[lift]\nPosition x=90 y=140\nVelocity\nBody kind=kinematic\nCollider w=80 h=6\nTween x=120 seconds=2 back=true repeat=true\n";
const BELT: &str =
    "[lift]\nPosition x=90 y=140\nVelocity x=60\nBody kind=kinematic\nCollider w=80 h=6\n";

#[test]
fn a_character_rides_there_and_back() {
    for friction in ["friction=0", "friction=0.1", ""] {
        // With a rule that stops the hero in each frame, as the guide writes it, and without.
        for stop in [false, true] {
            let mut s = sc(&(LIFT.to_string() + &hero(friction)));
            let (mut far, mut off) = (0.0_f32, 0.0_f32);
            play(&mut s.world, 600, |w| {
                if stop {
                    speed(w, "hero").x = 0.0;
                }
                let [x, y] = at(w, "hero");
                assert!((131.9..132.2).contains(&y) || w.frame() < 20, "{y}");
                far = far.max(x);
                off = off.max((x - at(w, "lift")[0] + 10.0).abs());
            });
            assert!(far > 195.0, "{friction} {stop}: {far}");
            assert!(off < 0.5, "{friction} {stop}: {off}");
        }
    }
}

#[test]
fn it_walks_on_a_platform_as_on_the_ground() {
    for walk in [30.0, -30.0] {
        let mut s = sc(&(BELT.to_string() + &hero("friction=0").replace("x=80", "x=90")));
        play(&mut s.world, 60, |w| speed(w, "hero").x = walk);
        let on = at(&s.world, "hero")[0] - at(&s.world, "lift")[0];
        assert!((on - walk).abs() < 1.5, "{on}");
        assert_eq!(speed(&mut s.world, "hero").x, walk);
    }
}

#[test]
fn a_jump_takes_the_speed_of_the_platform_along() {
    let mut s = sc(&(BELT.to_string() + &hero("friction=0")));
    play(&mut s.world, 30, |_| ());
    assert!(speed(&mut s.world, "hero").x.abs() < 0.1);
    speed(&mut s.world, "hero").y = -150.0;
    play(&mut s.world, 10, |_| ());
    assert!((speed(&mut s.world, "hero").x - 60.0).abs() < 0.1);
    // Down again on the same spot, and that speed isn't counted twice.
    play(&mut s.world, 60, |_| ());
    let on = at(&s.world, "hero")[0] - at(&s.world, "lift")[0];
    assert!((on + 10.0).abs() < 1.5, "{on}");
    assert!(speed(&mut s.world, "hero").x.abs() < 0.1);
}

#[test]
fn it_rides_on_a_crate_too() {
    let crate_ = "[crate]\nPosition x=80 y=132\nBody\nCollider w=12 h=10\n";
    let mut s = sc(&(LIFT.to_string() + crate_ + &hero("friction=0").replace("132", "122")));
    let mut off = 0.0_f32;
    play(&mut s.world, 480, |w| {
        off = off.max((at(w, "hero")[0] - at(w, "lift")[0] + 10.0).abs());
    });
    assert!(off < 1.5, "{off}");
    assert!(at(&s.world, "hero")[1] < 124.0);
}

#[test]
fn ice_stays_slippery() {
    // Ice that moves carries nobody, and neither does a crate of ice take part.
    let ice = BELT.replace("h=6", "h=6 friction=0");
    let mut s = sc(&(ice + &hero("")));
    play(&mut s.world, 30, |_| ());
    assert!((at(&s.world, "hero")[0] - 80.0).abs() < 0.1);
    let block = "[hero]\nPosition x=80 y=132\nBody\nCollider w=8 h=10 friction=0\n";
    let mut s = sc(&(BELT.to_string() + block));
    play(&mut s.world, 30, |_| ());
    assert!((at(&s.world, "hero")[0] - 80.0).abs() < 0.1);
    // On ice that stands still, a hero slides on.
    let floor = "[floor]\nPosition x=90 y=140\nBody kind=fixed\nCollider w=400 h=6 friction=0\n";
    let mut s = sc(&(floor.to_string() + &hero("")));
    speed(&mut s.world, "hero").x = 40.0;
    play(&mut s.world, 60, |_| ());
    assert!((at(&s.world, "hero")[0] - 120.0).abs() < 1.0);
}

#[test]
fn a_platform_pushes_from_the_side_and_carries_no_one_there() {
    let floor = "[floor]\nPosition x=90 y=160\nBody kind=fixed\nCollider w=600 h=10\n";
    let wall =
        "[lift]\nPosition x=40 y=130\nVelocity x=60\nBody kind=kinematic\nCollider w=20 h=60\n";
    let mut s = sc(&(floor.to_string() + wall + &hero("friction=0").replace("132", "149")));
    play(&mut s.world, 60, |w| speed(w, "hero").x = 0.0);
    let [x, y] = at(&s.world, "hero");
    assert!(
        (x - 114.0).abs() < 1.5 && (y - 150.0).abs() < 0.5,
        "{x} {y}"
    );
    // Beside it in the air, a hero falls as fast as ever.
    let mut s = sc(&(wall.to_string() + &hero("friction=0").replace("x=80 y=132", "x=54 y=110")));
    play(&mut s.world, 20, |_| ());
    let y = at(&s.world, "hero")[1];
    let mut free = sc(&hero("friction=0").replace("x=80 y=132", "x=54 y=110"));
    play(&mut free.world, 20, |_| ());
    assert!((y - at(&free.world, "hero")[1]).abs() < 0.5, "{y}");
}

#[test]
fn a_tilemap_beside_the_platform_stops_the_rider() {
    // The wall of tiles starts at x=120, and the lift goes on below it.
    let map = "[level]\nPosition x=120 y=80\nBody kind=fixed\nTilemap file=wall.txt tile=8 legend=\"##5b6ea8\" solid=\"#\"\n";
    for stop in [false, true] {
        let mut s = sc(&(map.to_string() + LIFT + &hero("friction=0")));
        let map = id(&s.world, "level");
        let tiles = s.world.get_mut::<Tilemap>(map).unwrap();
        tiles.fill("##\n##\n##\n##\n##\n##\n");
        let mut far = 0.0_f32;
        play(&mut s.world, 720, |w| {
            if stop {
                speed(w, "hero").x = 0.0;
            }
            far = far.max(at(w, "hero")[0]);
        });
        assert!((115.0..117.0).contains(&far), "{far}");
        // It never went through, and the lift took it back to the left each time.
        let [x, y] = at(&s.world, "hero");
        assert!(
            x < 60.0 || y > 140.0 || (x <= 117.0 && y < 133.0),
            "{x} {y}"
        );
    }
}

#[test]
fn a_ride_goes_on_after_a_saved_game() {
    let mut s = sc(&(LIFT.to_string() + &hero("friction=0")));
    play(&mut s.world, 50, |_| ());
    let mut loaded = scene::load(&scene::save_game(&s, &reg()), &reg(), 0).unwrap();
    for w in [&mut s.world, &mut loaded.world] {
        play(w, 100, |_| ());
    }
    assert_eq!(s.world.state_hash(), loaded.world.state_hash());
}

/// The first of three reaches a wall while the platform goes on under them.
#[test]
fn riders_at_a_wall_are_not_pressed_into_each_other() {
    let mut s = sc(&(LIFT.to_string()
        + "[wall]\nPosition x=150 y=110\nBody kind=fixed\nCollider w=10 h=50\n"
        + "[a]\nPosition x=120 y=130\nVelocity\nBody fixed_rotation=true\nCollider w=8 h=10 friction=0\n"
        + "[b]\nPosition x=100 y=130\nVelocity\nBody fixed_rotation=true\nCollider w=8 h=10\n"
        + "[c]\nPosition x=70 y=130\nVelocity\nBody\nCollider w=8 h=8\n"));
    play(&mut s.world, 75, |w| {
        let [a, b, c] = ["a", "b", "c"].map(|n| at(w, n)[0]);
        assert!(
            a < 141.2 && a - b > 7.5 && b - c > 7.5,
            "{}: {a} {b} {c}",
            w.frame()
        );
    });
    // Nothing throws them back.
    assert!((at(&s.world, "a")[0] - 141.0).abs() < 0.1);
    assert!((at(&s.world, "b")[0] - 133.0).abs() < 0.2);
    assert!(speed(&mut s.world, "b").x.abs() < 1.0);
}

#[test]
fn it_rides_in_3d() {
    let lift = "[lift]\nTransform\nBody kind=kinematic\nCollider3d w=4 h=0.4 d=4\n";
    let hero = "[hero]\nTransform x=1 y=0.7 z=1\nVelocity3d\nBody fixed_rotation=true\nCollider3d w=0.6 h=1 d=0.6 friction=0\n";
    for way in [
        "Tween x=5 seconds=2 back=true repeat=true\n",
        "Tween x=3 z=-4 seconds=2 back=true repeat=true\n",
    ] {
        for stop in [false, true] {
            let mut s = sc(&format!("{lift}{way}{hero}"));
            let (mut off, mut far) = (0.0_f32, 0.0_f32);
            play(&mut s.world, 480, |w| {
                if stop {
                    let e = id(w, "hero");
                    let v = w.get_mut::<Velocity3d>(e).unwrap();
                    (v.x, v.z) = (0.0, 0.0);
                }
                let (h, l) = (at3(w, "hero"), at3(w, "lift"));
                assert!(h[1] > 0.65, "{h:?}");
                off = off
                    .max((h[0] - l[0] - 1.0).abs())
                    .max((h[2] - l[2] - 1.0).abs());
                far = far.max(h[0]);
            });
            assert!(off < 0.05 && far > 3.9, "{way} {stop}: {off} {far}");
        }
    }
    // A jump keeps the speed.
    let mut s = sc(&format!("{}Velocity3d x=2\n{hero}", lift));
    play(&mut s.world, 30, |_| ());
    let e = id(&s.world, "hero");
    s.world.get_mut::<Velocity3d>(e).unwrap().y = 4.0;
    play(&mut s.world, 10, |_| ());
    assert!((s.world.get::<Velocity3d>(e).unwrap().x - 2.0).abs() < 0.01);
}
