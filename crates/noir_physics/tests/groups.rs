//! Things that pass through each other, and platforms to jump up through.

use noir_core::components::{Position, Velocity};
use noir_core::scene::{self, Registry, Scene, find};
use noir_core::space::Transform;
use noir_core::{Schedule, World};
use noir_physics::groups::{Group, check};
use noir_physics::touches::Touches;

fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}

fn load(text: &str) -> Scene {
    scene::load(&format!("noir-scene 1\n{text}"), &registry(), 0).unwrap()
}

fn at(w: &World, id: &str) -> [f32; 2] {
    let p = w.get::<Position>(find(w, id).unwrap()).unwrap();
    [p.x, p.y]
}

fn run(w: &mut World, frames: usize) {
    let schedule: Schedule = noir_physics::scene_schedule();
    for _ in 0..frames {
        schedule.run_frame(w);
    }
}

const PILE: &str = "
[ground]
Position x=0 y=100
Body kind=fixed
Collider w=400 h=10
[ghost]
Position x=0 y=60
Body
Collider w=8 h=8
Group name=ghost ignores=\"rock coin\"
Touches
[rock]
Position x=0 y=91
Body kind=fixed
Collider w=8 h=8
Group name=rock
[wood]
Position x=50 y=91
Body kind=fixed
Collider w=8 h=8
Group name=wood
[other]
Position x=50 y=60
Body
Collider w=8 h=8
Group name=ghost ignores=rock
[bell]
Position x=0 y=70
Body kind=fixed
Collider w=20 h=4 sensor=true
Group name=coin
Touches
";

#[test]
fn groups_pass_through_what_they_ignore() {
    let mut s = load(PILE);
    check(&s.world).unwrap();
    let w = &mut s.world;
    for _ in 0..120 {
        run(w, 1);
        let bell = w.get::<Touches>(find(w, "bell").unwrap()).unwrap();
        assert_eq!(bell.count, 0, "a sensor is ignored too");
    }
    assert!((at(w, "ghost")[1] - 91.0).abs() < 0.1, "through the rock");
    assert!((at(w, "other")[1] - 83.0).abs() < 0.1, "on the wood");
    let ghost = find(w, "ghost").unwrap();
    let ground = find(w, "ground").unwrap();
    assert_eq!(w.get::<Touches>(ghost).unwrap().thing, Some(ground));
    // Changed while it sleeps, the thing on top falls.
    run(w, 600);
    let wood = find(w, "wood").unwrap();
    w.get_mut::<Group>(wood).unwrap().ignores = "ghost".into();
    run(w, 60);
    assert!(
        (at(w, "other")[1] - 91.0).abs() < 0.1,
        "{:?}",
        at(w, "other")
    );
}

const LEDGE: &str = "
[ground]
Position x=0 y=100
Body kind=fixed
Collider w=400 h=10
[ledge]
Position x=0 y=60
Body kind=fixed
Collider w=60 h=6
OneWay
Group name=ledge
[hero]
Position x=0 y=89
Velocity
Body fixed_rotation=true
Collider w=8 h=12 friction=0
Touches
Group name=hero
";

#[test]
fn a_one_way_platform_holds_from_above_only() {
    // Where it starts and how fast it jumps shouldn't matter.
    for i in 0..40 {
        let mut s = load(LEDGE);
        check(&s.world).unwrap();
        let w = &mut s.world;
        let hero = find(w, "hero").unwrap();
        w.get_mut::<Position>(hero).unwrap().x = i as f32 - 20.0;
        run(w, 5);
        w.get_mut::<Velocity>(hero).unwrap().y = -250.0 - 5.0 * i as f32;
        let mut top = 100.0f32;
        for _ in 0..120 {
            run(w, 1);
            top = top.min(at(w, "hero")[1]);
        }
        assert!(top < 50.0, "{i}: it goes up through it, to {top}");
        let y = at(w, "hero")[1];
        assert!((y - 51.0).abs() < 0.1, "{i}: and lands on it, at {y}");
        assert!(w.get::<Touches>(hero).unwrap().below);
        // It jumps off as from any floor.
        w.get_mut::<Velocity>(hero).unwrap().y = -100.0;
        run(w, 5);
        assert!(at(w, "hero")[1] < 46.0, "{i}");
        run(w, 60);
        assert!((at(w, "hero")[1] - 51.0).abs() < 0.1, "{i}");
        // To climb down, ignore it for a moment.
        w.get_mut::<Group>(hero).unwrap().ignores = "ledge".into();
        run(w, 5);
        w.get_mut::<Group>(hero).unwrap().ignores = String::new();
        run(w, 90);
        let y = at(w, "hero")[1];
        assert!((y - 89.0).abs() < 0.1, "{i}: down again, at {y}");
    }
}

#[test]
fn a_short_jump_falls_back() {
    let mut s = load(LEDGE);
    let w = &mut s.world;
    run(w, 5);
    let hero = find(w, "hero").unwrap();
    // Its middle gets as high as the platform's, and then it falls out again.
    for speed in (120..=220).step_by(4) {
        w.get_mut::<Velocity>(hero).unwrap().y = -speed as f32;
        for _ in 0..70 {
            run(w, 1);
            let y = at(w, "hero")[1];
            assert!(y > 48.0, "{speed}: nothing throws it up, {y}");
        }
        assert!((at(w, "hero")[1] - 89.0).abs() < 0.1, "{speed}");
    }
    // It walks through from the side as well.
    let p = w.get_mut::<Position>(hero).unwrap();
    (p.x, p.y) = (-45.0, 60.0);
    let v = w.get_mut::<Velocity>(hero).unwrap();
    (v.x, v.y) = (200.0, -40.0);
    run(w, 25);
    assert!(at(w, "hero")[0] > 30.0, "{:?}", at(w, "hero"));
}

#[test]
fn a_fast_fall_lands_on_it() {
    for i in 0..30 {
        let mut s = load(LEDGE);
        let w = &mut s.world;
        let hero = find(w, "hero").unwrap();
        w.get_mut::<Position>(hero).unwrap().y = -100.0 - i as f32 * 7.3;
        w.get_mut::<Velocity>(hero).unwrap().y = 200.0;
        run(w, 120);
        let y = at(w, "hero")[1];
        assert!((y - 51.0).abs() < 0.1, "{i}: {y}");
    }
}

#[test]
fn one_way_tiles_and_a_moving_ledge() {
    let mut s = load(
        "
[map]
Position
Tilemap file=a tile=10 solid=\"=\"
Body kind=fixed
OneWay
[hero]
Position x=25 y=80
Velocity y=-330
Body fixed_rotation=true
Collider w=8 h=8 friction=0
[lift]
Position x=200 y=100
Velocity
Body kind=kinematic
Collider w=40 h=6
OneWay
Tween y=-50 seconds=1 back=true repeat=true
[rider]
Position x=200 y=130
Velocity y=-300
Body fixed_rotation=true
Collider w=8 h=8
",
    );
    let w = &mut s.world;
    let read = |_: &str| Ok("..........\n..........\n..........\n======....\n".to_string());
    noir_core::tilemap::read_files_with(w, &read).unwrap();
    run(w, 90);
    assert!((at(w, "hero")[1] - 26.0).abs() < 0.1, "{:?}", at(w, "hero"));
    // Along it, nothing catches on the edges of the tiles.
    let hero = find(w, "hero").unwrap();
    for _ in 0..25 {
        w.get_mut::<Velocity>(hero).unwrap().x = 60.0;
        run(w, 1);
        assert!((at(w, "hero")[1] - 26.0).abs() < 0.1);
    }
    assert!((at(w, "hero")[0] - 50.0).abs() < 0.2, "{:?}", at(w, "hero"));
    for _ in 0..240 {
        run(w, 1);
        let above = at(w, "lift")[1] - at(w, "rider")[1];
        assert!((above - 7.0).abs() < 1.5, "it rides along: {above}");
    }
}

#[test]
fn a_saved_game_goes_on_the_same_way() {
    let mut s = load(&format!("{LEDGE}{}", PILE.replace("[ground]", "[ground2]")));
    let hero = find(&s.world, "hero").unwrap();
    run(&mut s.world, 5);
    s.world.get_mut::<Velocity>(hero).unwrap().y = -300.0;
    for frames in [9, 3, 30, 300] {
        run(&mut s.world, frames);
        let mut again = scene::load(&scene::save_game(&s, &registry()), &registry(), 0).unwrap();
        assert_eq!(again.world.state_hash(), s.world.state_hash());
        for _ in 0..40 {
            run(&mut s.world, 1);
            run(&mut again.world, 1);
            assert_eq!(again.world.state_hash(), s.world.state_hash());
        }
    }
}

#[test]
fn groups_work_in_3d_and_for_walkers() {
    let mut s = load(
        "
[floor]
Transform y=-0.5
Body kind=fixed
Collider3d w=40 h=1 d=40
[wall]
Transform z=-3 y=1
Body kind=fixed
Collider3d w=4 h=2 d=0.4
Group name=mist
[ball]
Transform y=5 z=-3
Body
Collider3d shape=ball r=0.5
Group name=ball ignores=mist
[me]
Transform y=1
Body kind=kinematic
Collider3d shape=capsule r=0.4 h=1.8
Walker go_z=-1
Group name=me ignores=\"mist, ball\"
",
    );
    check(&s.world).unwrap();
    run(&mut s.world, 120);
    let at = |id| {
        *s.world
            .get::<Transform>(find(&s.world, id).unwrap())
            .unwrap()
    };
    assert!((at("ball").y - 0.5).abs() < 0.05, "{:?}", at("ball"));
    assert!(at("me").z < -5.0, "{:?}", at("me"));
}

#[test]
fn mistakes_are_clear() {
    let says = |t: &str| check(&load(t).world).unwrap_err();
    assert!(says("[a]\nPosition\nGroup name=a\n").contains("[a]: `Group` needs a `Body`"));
    assert!(says("[a]\nPosition\nOneWay\n").contains("[a]: `OneWay` needs a `Body`"));
    let two = says("[a]\nPosition\nBody\nCollider w=1 h=1\nGroup name=\"a b\"\n");
    assert!(two.contains("single word"), "{two}");
}
