//! What a `Ray` meets and whether a `Sight` sees its target.

use noir_core::World;
use noir_core::components::{Angle, Position};
use noir_core::scene::{self, Registry, find};
use noir_core::space::Transform;
use noir_core::tilemap::Tilemap;
use noir_physics::scene_schedule;
use noir_physics::sight::{Ray, Sight};

fn load(t: &str) -> World {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    scene::load(&format!("noir-scene 1\ngravity 0 0\n{t}"), &r, 0)
        .unwrap()
        .world
}
fn step(w: &mut World) {
    scene_schedule().run_frame(w);
}
fn ray(w: &World) -> (Option<String>, f32, [f32; 3]) {
    let r = w.get::<Ray>(find(w, "gun").unwrap()).unwrap();
    let name = r.thing.map(|e| {
        w.get::<noir_core::components::Name>(e)
            .map_or(String::new(), |n| n.0.clone())
    });
    (name, r.distance, [r.end_x, r.end_y, r.end_z])
}
fn sees(w: &World) -> bool {
    w.get::<Sight>(find(w, "eye").unwrap()).unwrap().sees
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

const CRATE: &str =
    "[crate]\nPosition x=50 y=10\nBody kind=kinematic fixed_rotation=true\nCollider w=10 h=10\n";

#[test]
fn a_ray_ends_at_the_first_thing() {
    let mut w = load(&format!(
        "[gun]\nPosition x=10 y=10\nBody kind=fixed\nCollider w=4 h=4\nRay x=100\n\
         [coin]\nPosition x=30 y=10\nBody kind=fixed\nCollider w=4 h=4 sensor=true\n{CRATE}\
         [wall]\nPosition x=80 y=10\nBody kind=fixed\nCollider w=4 h=40\n"
    ));
    step(&mut w);
    // Neither its own box nor the coin is in the way.
    let (name, far, end) = ray(&w);
    assert_eq!(name.as_deref(), Some("crate"));
    assert!(
        near(far, 35.0) && near(end[0], 45.0) && near(end[1], 10.0),
        "{far} {end:?}"
    );
    // The crate moves away, and the wall is next.
    let e = find(&w, "crate").unwrap();
    w.get_mut::<Position>(e).unwrap().y = 60.0;
    step(&mut w);
    assert_eq!(ray(&w).0.as_deref(), Some("wall"));
    // It turns with its thing, here a quarter down.
    let gun = find(&w, "gun").unwrap();
    w.insert(gun, Angle(std::f32::consts::FRAC_PI_2));
    step(&mut w);
    let (name, far, end) = ray(&w);
    assert_eq!(name, None);
    assert!(
        near(far, 100.0) && near(end[0], 10.0) && near(end[1], 110.0),
        "{far} {end:?}"
    );
    w.get_mut::<Ray>(gun).unwrap().x = 1e30;
    step(&mut w);
    assert!(
        ray(&w).1.is_finite() && ray(&w).2[1] > 1e29,
        "{:?}",
        ray(&w)
    );
    w.get_mut::<Ray>(gun).unwrap().x = 0.0;
    step(&mut w);
    assert_eq!((ray(&w).0, ray(&w).1), (None, 0.0));
}

#[test]
fn a_ray_goes_through_what_its_group_ignores() {
    let gun = "[gun]\nPosition x=10 y=10\nRay x=100\nGroup name=gun ignores=glass\n";
    let mut w = load(&format!("{gun}{CRATE}Group name=glass\n"));
    step(&mut w);
    assert_eq!(ray(&w).0, None);
    let mut w = load(&format!("{gun}{CRATE}Group name=wood\n"));
    step(&mut w);
    assert_eq!(ray(&w).0.as_deref(), Some("crate"));
}

#[test]
fn an_eye_sees_what_is_near_and_in_front_and_free() {
    let mut w = load(&format!(
        "[eye]\nPosition x=10 y=10\nSight target=hero range=60 angle=90\n\
         [hero]\nPosition x=60 y=30\nBody kind=kinematic\nCollider w=4 h=4\n{CRATE}"
    ));
    let mut at = |x: f32, y: f32| {
        let e = find(&w, "hero").unwrap();
        *w.get_mut::<Position>(e).unwrap() = Position { x, y };
        step(&mut w);
        sees(&w)
    };
    assert!(at(40.0, 30.0));
    assert!(!at(65.0, 10.0), "the crate is in between");
    assert!(!at(65.0, 40.0), "too far");
    assert!(!at(20.0, 40.0) && !at(-10.0, 10.0), "not in front");
    // The other way round, and with eyes everywhere.
    let e = find(&w, "eye").unwrap();
    w.get_mut::<Sight>(e).unwrap().facing = 180.0;
    step(&mut w);
    assert!(sees(&w));
    let mut s = w.get::<Sight>(e).unwrap().clone();
    (s.facing, s.angle) = (0.0, 360.0);
    w.insert(e, s);
    step(&mut w);
    assert!(sees(&w));
    let hero = find(&w, "hero").unwrap();
    w.get_mut::<Position>(hero).unwrap().x = f32::NAN;
    step(&mut w);
    assert!(!sees(&w));
    w.despawn(hero);
    step(&mut w);
    assert!(!sees(&w));
}

#[test]
fn solid_tiles_are_in_the_way_without_a_body() {
    let mut w = load(
        "[map]\nPosition\nTilemap tile=10 solid=#\n[eye]\nPosition x=5 y=15\nSight target=hero\n\
             [hero]\nPosition x=45 y=15\n",
    );
    let map = find(&w, "map").unwrap();
    w.get_mut::<Tilemap>(map).unwrap().rows = [".....", "..#..", "....."]
        .map(|r| r.chars().collect())
        .to_vec();
    step(&mut w);
    assert!(!sees(&w));
    let hero = find(&w, "hero").unwrap();
    w.get_mut::<Position>(hero).unwrap().y = 5.0;
    let eye = find(&w, "eye").unwrap();
    w.get_mut::<Position>(eye).unwrap().y = 5.0;
    step(&mut w);
    assert!(sees(&w));
}

#[test]
fn both_work_in_3d() {
    let mut w = load(
        "[gun]\nTransform y=1\nRay z=-20\n[eye]\nTransform y=1\nSight target=hero range=20 angle=60\n\
         [hero]\nTransform y=1 z=-9\nBody kind=kinematic\nCollider3d w=1 h=2 d=1\n\
         [wall]\nTransform x=9 y=1\nBody kind=fixed\nCollider3d w=1 h=4 d=8\n",
    );
    step(&mut w);
    let (name, far, end) = ray(&w);
    assert_eq!(name.as_deref(), Some("hero"));
    assert!(near(far, 8.5) && near(end[2], -8.5), "{far} {end:?}");
    assert!(sees(&w));
    // A yaw of -90 looks along +x, as for a camera, and a pitch of 90 straight up.
    for name in ["gun", "eye"] {
        let e = find(&w, name).unwrap();
        w.get_mut::<Transform>(e).unwrap().yaw = -90.0;
    }
    step(&mut w);
    let (name, far, end) = ray(&w);
    assert_eq!(name.as_deref(), Some("wall"));
    assert!(
        near(far, 8.5) && near(end[0], 8.5) && near(end[2], 0.0),
        "{far} {end:?}"
    );
    assert!(!sees(&w));
    let gun = find(&w, "gun").unwrap();
    w.get_mut::<Transform>(gun).unwrap().pitch = 90.0;
    step(&mut w);
    assert!(near(ray(&w).2[1], 21.0), "{:?}", ray(&w));
}
