//! Bodies on tilemaps.

use noir_core::World;
use noir_core::components::{Position, Velocity};
use noir_core::scene::{self, Registry, Scene};
use noir_core::tilemap::Tilemap;
use noir_physics::{Contacts, scene_schedule};

const MAP: &str = "\
#..............................#
#..............................#
#..............................#
#..............................#
#..............................#
################################
";

fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}

/// A room of 8-unit tiles, with its floor at y 40, and what `more` says.
fn room(more: &str) -> Scene {
    let text = format!(
        "noir-scene 1\n[level]\nPosition\nTilemap file=m.txt solid=\"#\"\nBody kind=fixed\n{more}"
    );
    let mut s = scene::load(&text, &registry(), 0).unwrap();
    fill(&mut s.world);
    s
}

fn fill(w: &mut World) {
    let level = scene::find(w, "level").unwrap();
    w.get_mut::<Tilemap>(level).unwrap().fill(MAP);
}

fn at(w: &World, id: &str) -> Position {
    *w.get(scene::find(w, id).unwrap()).unwrap()
}

#[test]
fn bodies_land_on_solid_tiles_and_nowhere_else() {
    let mut s = room(
        "[box]\nPosition x=60 y=10\nBody\nCollider w=6 h=6\n\
         [ball]\nPosition x=100 y=10\nBody\nCollider shape=ball r=3\n\
         [out]\nPosition x=300 y=10\nBody\nCollider w=6 h=6\n",
    );
    scene_schedule().run_frames(&mut s.world, 120);
    for id in ["box", "ball"] {
        let p = at(&s.world, id);
        assert!((p.y - 37.0).abs() < 0.2, "{id}: {p:?}");
    }
    assert!(at(&s.world, "out").y > 500.0, "beside the map is nothing");
    let level = scene::find(&s.world, "level").unwrap();
    assert!(s.world.get::<Velocity>(level).is_none());
}

/// A wall whose rows differ behind its face, so it's made of several boxes.
const WALL: &str = "\
.##.............................
###.............................
.##.............................
..#.............................
###.............................
################################
";

#[test]
fn nothing_trips_over_the_seams() {
    let mut s = room(
        "[walker]\nPosition x=12 y=36.9\nVelocity\nBody fixed_rotation=true\nCollider w=6 h=6 friction=0\n\
         [ball]\nPosition x=130 y=36.9\nVelocity\nBody\nCollider shape=ball r=3\n",
    );
    let schedule = scene_schedule();
    let (walker, ball) = (
        scene::find(&s.world, "walker").unwrap(),
        scene::find(&s.world, "ball").unwrap(),
    );
    schedule.run_frames(&mut s.world, 30);
    s.world.get_mut::<Velocity>(ball).unwrap().x = 90.0;
    let mut highest = 40.0f32;
    for _ in 0..90 {
        s.world.get_mut::<Velocity>(walker).unwrap().x = 60.0;
        schedule.run_frame(&mut s.world);
        for id in ["walker", "ball"] {
            highest = highest.min(at(&s.world, id).y);
        }
    }
    let (w, b) = (at(&s.world, "walker"), at(&s.world, "ball"));
    assert!(w.x > 12.0 + 89.0, "the walker lost speed: {w:?}");
    assert!(b.x > 130.0 + 75.0, "the ball lost speed: {b:?}");
    assert!(highest > 36.8, "something hopped to {highest}");
}

/// Pressed against a wall of several boxes, everything falls as fast as beside it.
#[test]
fn nothing_catches_on_a_wall() {
    let schedule = scene_schedule();
    for speed in [0.0, 60.0, 250.0, 600.0] {
        for (shape, body) in [
            ("w=6 h=6", "fixed_rotation=true"),
            ("shape=ball r=3", "fixed_rotation=true"),
            ("shape=ball r=3", ""),
        ] {
            for start in [3.1, 4.0, 4.7] {
                let thing = |id, x| {
                    format!(
                        "[{id}]\nPosition x={x} y={start}\nVelocity\nBody {body}\nCollider {shape} friction=0\n"
                    )
                };
                let mut s = room(&(thing("a", 27.2) + &thing("b", 100.0)));
                let level = scene::find(&s.world, "level").unwrap();
                s.world.get_mut::<Tilemap>(level).unwrap().fill(WALL);
                let a = scene::find(&s.world, "a").unwrap();
                for _ in 0..18 {
                    s.world.get_mut::<Velocity>(a).unwrap().x = -speed;
                    schedule.run_frame(&mut s.world);
                }
                let falls = |e| s.world.get::<Velocity>(e).unwrap().y;
                let b = scene::find(&s.world, "b").unwrap();
                let (va, vb) = (falls(a), falls(b));
                let (a, b) = (at(&s.world, "a"), at(&s.world, "b"));
                let name = format!("{shape} {body} {speed} {start}: {a:?} {b:?}");
                assert!(a.x > 24.0, "went through: {name}");
                assert!((va - vb).abs() < 0.5, "{va} instead of {vb}: {name}");
                // Rapier's check for fast bodies may cost part of a frame at a seam.
                assert!(b.y - a.y < 2.0 * vb / 60.0, "{name}");
            }
        }
    }
}

/// A ledge that is really there holds, also right beside a wall.
#[test]
fn a_ledge_beside_a_wall_holds() {
    let mut s = room("[box]\nPosition x=19.05 y=4\nVelocity\nBody\nCollider w=6 h=6 friction=0\n");
    let level = scene::find(&s.world, "level").unwrap();
    s.world.get_mut::<Tilemap>(level).unwrap().fill(
        "\
##......
##......
####....
##......
########
",
    );
    let e = scene::find(&s.world, "box").unwrap();
    let schedule = scene_schedule();
    for _ in 0..120 {
        s.world.get_mut::<Velocity>(e).unwrap().x = -30.0;
        schedule.run_frame(&mut s.world);
    }
    let p = at(&s.world, "box");
    assert!((p.y - 13.0).abs() < 0.2, "{p:?}");
}

#[test]
fn a_tile_that_goes_away_lets_go() {
    let mut s = room("[box]\nPosition x=60 y=30\nBody\nCollider w=6 h=6\n");
    let schedule = scene_schedule();
    schedule.run_frames(&mut s.world, 300);
    assert!(at(&s.world, "box").y < 38.0);
    let level = scene::find(&s.world, "level").unwrap();
    s.world.get_mut::<Tilemap>(level).unwrap().rows[5][7] = '.';
    schedule.run_frames(&mut s.world, 60);
    assert!(at(&s.world, "box").y > 60.0);
    // Without its body the whole map lets go, and the contact ends.
    let mut s = room("[box]\nPosition x=60 y=30\nBody\nCollider w=6 h=6\n");
    schedule.run_frames(&mut s.world, 60);
    let level = scene::find(&s.world, "level").unwrap();
    s.world.remove::<noir_physics::Body>(level);
    schedule.run_frame(&mut s.world);
    let ended = &s.world.resource::<Contacts>().unwrap().0;
    assert!(ended.iter().any(|c| !c.started), "{ended:?}");
}

#[test]
fn a_save_on_tiles_goes_on_the_same() {
    let mut s = room(
        "[a]\nPosition x=60 y=20\nBody\nCollider w=6 h=6\n[b]\nPosition x=63 y=5\nBody\nCollider shape=ball r=4\n",
    );
    let schedule = scene_schedule();
    schedule.run_frames(&mut s.world, 40);
    let saved = scene::save_game(&s, &registry());
    let mut again = scene::load(&saved, &registry(), 0).unwrap();
    fill(&mut again.world);
    for _ in 0..200 {
        schedule.run_frame(&mut s.world);
        schedule.run_frame(&mut again.world);
        assert_eq!(s.world.state_hash(), again.world.state_hash());
    }
}

/// Windows and Linux both have to land on this one.
#[test]
fn hash_on_tiles_is_the_same_on_every_platform() {
    let balls: String = (0..40)
        .map(|i| {
            let (x, y) = (14 + i % 20 * 11, 4 + i / 20 * 9);
            format!("[b{i}]\nPosition x={x} y={y}\nBody\nCollider shape=ball r=4 restitution=0.5\n")
        })
        .collect();
    let mut s = room(&balls);
    scene_schedule().run_frames(&mut s.world, 600);
    assert_eq!(format!("{:016x}", s.world.state_hash()), "564f46b5438d7f44");
}

#[test]
fn a_body_that_cannot_work_is_a_mistake() {
    let check = |body: &str| {
        let text = format!("noir-scene 1\n[m]\nPosition\nTilemap file=m.txt {body}\n");
        let s = scene::load(&text, &registry(), 0).unwrap();
        noir_physics::tiles::check(&s.world)
    };
    let e = check("solid=\"#\"\nBody").unwrap_err();
    assert!(e.contains("m.txt") && e.contains("kind=fixed"), "{e}");
    let e = check("\nBody kind=fixed").unwrap_err();
    assert!(e.contains("solid="), "{e}");
    check("solid=\"#\"\nBody kind=fixed").unwrap();
    check("").unwrap();
}
