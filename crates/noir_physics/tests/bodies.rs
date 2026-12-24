//! Bodies as game code uses them: saved, despawned, turned, edited and ended mid-play.

use noir_core::components::*;
use noir_core::scene::{self, Registry, Scene, find};
use noir_core::space::Transform;
use noir_core::{Entity, World};
use noir_physics::arcade::{count, set_count};
use noir_physics::joints::{Joint, JointKind};
use noir_physics::space3d::Collider3d;
use noir_physics::{Body, BodyKind, Collider, Contacts, Gravity, query, scene_schedule};

fn reg() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}
fn sc(t: &str) -> Scene {
    scene::load(&format!("noir-scene 1\n{t}"), &reg(), 0).unwrap()
}
fn run(w: &mut World, n: u64) {
    scene_schedule().run_frames(w, n)
}
fn id(w: &World, n: &str) -> Entity {
    find(w, n).unwrap()
}
fn p(w: &World, n: &str) -> Position {
    *w.get::<Position>(id(w, n)).unwrap()
}
fn reload(s: &Scene) -> Result<Scene, String> {
    scene::load(&scene::save_game(s, &reg()), &reg(), 0).map_err(|e| e.to_string())
}
const BRICK: &str = "[ball]\nPosition x=0 y=0\nVelocity y=-100\nBody fixed_rotation=true\nCollider shape=ball r=3 restitution=1 friction=0\nBouncer speed=100\n[brick]\nPosition x=0 y=-40\nBody kind=fixed\nCollider w=20 h=8\nScorer counter=score despawn=true\n[score]\nText text=0\nCounter\n";
const DROP: &str = "[ball]\nPosition x=0 y=0\nBody\nCollider shape=ball r=5\n[floor]\nPosition y=30\nBody kind=fixed\nCollider w=100 h=10\n";

/// How far a ball falls in half a second in a scene with this setting.
fn falls(line: &str, code: Option<Gravity>) -> [f32; 2] {
    let ball = "[a]\nPosition\nBody\nCollider shape=ball r=2\n";
    let mut s = sc(&format!("{line}\n{ball}"));
    if let Some(g) = code {
        s.world.insert_resource(g);
    }
    run(&mut s.world, 15);
    // A save in between keeps it.
    let mut w = match code {
        None => reload(&s).unwrap().world,
        Some(_) => s.world,
    };
    run(&mut w, 15);
    let at = p(&w, "a");
    [at.x, at.y]
}

#[test]
fn a_scene_sets_its_gravity() {
    assert_eq!(falls("gravity 0 0", None), [0.0, 0.0]);
    assert_eq!(falls("gravity 0 600", None), falls("", None));
    let [x, y] = falls("gravity -300 0", None);
    assert!(x < -30.0 && y == 0.0, "{x} {y}");
    // A game's own code wins.
    assert_eq!(
        falls("gravity 0 0", Some(Gravity(noir_physics::DEFAULT_GRAVITY))),
        falls("", None)
    );
    for bad in ["gravity 5", "gravity 0 down", "gravity 0 inf"] {
        let e = noir_core::scene::load(&format!("noir-scene 1\n{bad}\n"), &reg(), 1);
        assert!(e.is_err_and(|e| e.message.contains("gravity")), "{bad}");
    }
}

#[test]
fn save_on_the_frame_a_brick_breaks_loads() {
    let mut s = sc(BRICK);
    s.world.insert_resource(Gravity([0., 0.]));
    for f in 0..40 {
        run(&mut s.world, 1);
        if let Err(e) = reload(&s) {
            panic!("saved after frame {f}: {e}")
        }
    }
}

#[test]
fn save_after_despawn_loads_3d() {
    let mut s =
        sc("[a]\nTransform y=5\nBody\nCollider3d\n[b]\nTransform x=9 y=5\nBody\nCollider3d\n");
    run(&mut s.world, 5);
    let b = id(&s.world, "b");
    s.world.despawn(b);
    if let Err(e) = reload(&s) {
        panic!("{e}")
    }
}

#[test]
fn reused_slot_keeps_its_own_body() {
    let mut s = sc(&format!(
        "{DROP}[coin]\nPosition x=200 y=0\nBody kind=fixed\nCollider w=4 h=4\n"
    ));
    run(&mut s.world, 10);
    let c = id(&s.world, "coin");
    s.world.despawn(c);
    let w = &mut s.world;
    let n = w.spawn();
    w.insert(n, Name("bullet".into()));
    w.insert(n, Position { x: 200., y: 100. });
    w.insert(
        n,
        Body {
            kind: BodyKind::Dynamic,
            fixed_rotation: false,
        },
    );
    w.insert(n, Collider::ball(1.));
    let mut l = reload(&s).unwrap();
    run(&mut s.world, 60);
    run(&mut l.world, 60);
    assert_eq!(
        p(&s.world, "bullet"),
        p(&l.world, "bullet"),
        "live vs loaded"
    );
}

#[test]
fn kinematic_player_triggers_fixed_sensor() {
    for kind in ["fixed", "kinematic"] {
        let mut s = sc(&format!(
            "[pl]\nPosition x=0\nVelocity x=60\nBody kind=kinematic\nCollider w=10 h=10\n[coin]\nPosition x=30\nBody kind={kind}\nCollider w=10 h=10 sensor=true\n"
        ));
        let mut n = 0;
        for _ in 0..60 {
            run(&mut s.world, 1);
            n += s.world.resource::<Contacts>().unwrap().0.len();
        }
        assert_eq!(n, 2, "{kind} sensor: start and stop");
    }
}

#[test]
fn tilted_fixed_body_is_a_ramp() {
    let mut s = sc(
        "[ramp]\nPosition x=0 y=50\nAngle deg=30\nBody kind=fixed\nCollider w=200 h=10 friction=0\n[ball]\nPosition x=0 y=0\nBody\nCollider shape=ball r=5\n",
    );
    run(&mut s.world, 100);
    let b = p(&s.world, "ball");
    assert!(
        b.x > 10.,
        "the ball should roll down a 30 degree ramp, it sits at {b:?}"
    );
}

#[test]
fn dynamic_body_keeps_its_scene_angle() {
    let mut s = sc("[a]\nPosition x=0 y=0\nAngle deg=30\nBody\nCollider w=10 h=10\n");
    run(&mut s.world, 1);
    assert!(
        s.world.get::<Angle>(id(&s.world, "a")).unwrap().0 > 0.5,
        "angle was reset to {:?}",
        s.world.get::<Angle>(id(&s.world, "a"))
    );
}

#[test]
fn door_moved_away_and_back_blocks() {
    let mut s = sc("[door]\nPosition x=100 y=0\nBody kind=fixed\nCollider w=10 h=10\n");
    let w = &mut s.world;
    let d = id(w, "door");
    run(w, 2);
    w.insert(d, Position { x: 100., y: 200. });
    run(w, 2);
    w.insert(d, Position { x: 100., y: 0. });
    run(w, 2);
    assert!(
        query::raycast(w, [0., 200.], [1., 0.], 500.).is_none(),
        "collider still at the old place"
    );
    assert!(
        query::raycast(w, [0., 0.], [1., 0.], 500.).is_some(),
        "no collider where the door is"
    );
}

#[test]
fn removing_a_joint_lets_go() {
    let mut s = sc(
        "[peg]\nBody kind=fixed\nPosition\nCollider w=2 h=2\n[bob]\nPosition x=0 y=40\nBody\nCollider shape=ball r=5\nJoint to=peg x=0 y=-40\n",
    );
    let w = &mut s.world;
    run(w, 60);
    let b = id(w, "bob");
    w.remove::<Joint>(b);
    run(w, 60);
    assert!(p(w, "bob").y > 100., "still hanging at {:?}", p(w, "bob"));
}

#[test]
fn gravity_change_wakes_resting_bodies() {
    let mut s = sc(DROP);
    let w = &mut s.world;
    run(w, 120);
    w.insert_resource(Gravity([0., -600.]));
    run(w, 60);
    assert!(
        p(w, "ball").y < 0.,
        "ball still on the floor at {:?}",
        p(w, "ball")
    );
}

#[test]
fn despawn_reports_contact_stop() {
    let mut s = sc(DROP);
    let w = &mut s.world;
    let (mut starts, mut stops) = (0, 0);
    for f in 0..120 {
        if f == 60 {
            let e = id(w, "floor");
            w.despawn(e);
        }
        run(w, 1);
        for c in &w.resource::<Contacts>().unwrap().0 {
            if c.started { starts += 1 } else { stops += 1 }
        }
    }
    assert_eq!((starts, stops), (1, 1));
}

#[test]
fn every_bouncer_stops_at_game_over() {
    let free = "[free]\nPosition x=500 y=0\nVelocity y=100\nBody fixed_rotation=true\nCollider shape=ball r=3 restitution=1 friction=0\nBouncer speed=100\n";
    let mut s = sc(&format!(
        "{free}{}",
        BRICK.replace("\nCounter\n", "\nCounter end_at=1 end_text=CLEARED\n")
    ));
    let w = &mut s.world;
    w.insert_resource(Gravity([0., 0.]));
    run(w, 40);
    let a = p(w, "free");
    run(w, 60);
    assert_eq!(w.get::<Text>(id(w, "score")).unwrap().text, "CLEARED");
    assert_eq!(a, p(w, "free"), "still moving after CLEARED");
}

#[test]
fn counter_ended_by_game_code_stops_bouncers() {
    let mut s = sc(
        "[b]\nPosition\nVelocity y=100\nBody fixed_rotation=true\nCollider shape=ball r=3 restitution=1 friction=0\nBouncer speed=100\n[lives]\nText text=3\nCounter value=3 end_at=0 end_text=OVER\n",
    );
    let w = &mut s.world;
    w.insert_resource(Gravity([0., 0.]));
    run(w, 2);
    set_count(w, "lives", 0.);
    run(w, 1);
    let a = p(w, "b");
    run(w, 60);
    assert_eq!(a, p(w, "b"), "ball flies on after OVER");
}

#[test]
fn counter_that_steps_past_end_at_ends() {
    let mut s = sc("[score]\nText text=0\nCounter end_at=5 end_text=WIN\n");
    let w = &mut s.world;
    for _ in 0..3 {
        count(w, "score", 2.);
    }
    assert_eq!(w.get::<Text>(id(w, "score")).unwrap().text, "WIN");
}

#[test]
fn joint_added_to_a_turned_body_starts_in_place() {
    let mut s = sc(
        "[a]\nPosition x=0 y=0\nBody\nCollider w=40 h=6\n[hit]\nPosition x=18 y=-40\nVelocity y=200\nBody\nCollider shape=ball r=3 density=5\n",
    );
    let w = &mut s.world;
    w.insert_resource(Gravity([0., 0.]));
    run(w, 60);
    let h = id(w, "hit");
    w.despawn(h);
    let a = id(w, "a");
    let (pa, an) = (p(w, "a"), w.get::<Angle>(a).unwrap().0);
    w.insert(a, Velocity { x: 0., y: 0. });
    let b = w.spawn();
    w.insert(b, Name("pin".into()));
    w.insert(
        b,
        Body {
            kind: BodyKind::Fixed,
            fixed_rotation: false,
        },
    );
    w.insert(b, Collider::rect(2., 2.));
    w.insert(
        b,
        Position {
            x: pa.x + 20. * an.cos(),
            y: pa.y + 20. * an.sin(),
        },
    );
    w.insert(
        b,
        Joint {
            kind: JointKind::Revolute,
            to: "a".into(),
            anchor: [0., 0.],
            to_anchor: None,
            axis: [1., 0.],
            min: 0.,
            max: 0.,
        },
    );
    run(w, 1);
    let q = p(w, "a");
    let d = (q.x - pa.x).hypot(q.y - pa.y);
    assert!(d < 3., "rod jumped {d} units in one frame: {pa:?} -> {q:?}");
}

#[test]
fn contacts_survive_a_save() {
    let mut s = sc(DROP);
    while s
        .world
        .resource::<Contacts>()
        .is_none_or(|c| c.0.is_empty())
    {
        run(&mut s.world, 1);
    }
    let l = reload(&s).unwrap();
    assert_eq!(
        s.world.resource::<Contacts>().map(|c| c.0.clone()),
        l.world.resource::<Contacts>().map(|c| c.0.clone())
    );
}

#[test]
fn removing_body_3d_removes_it() {
    let mut s = sc(
        "[ball]\nTransform y=1\nBody\nCollider3d\n[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=10 h=1 d=10\n",
    );
    let w = &mut s.world;
    run(w, 60);
    let f = id(w, "floor");
    w.remove::<Body>(f);
    assert!(w.get::<Collider3d>(f).is_some());
    run(w, 60);
    let y = w.get::<Transform>(id(w, "ball")).unwrap().y;
    assert!(y < 0., "still held at y={y}");
}

#[test]
fn removing_collider_2d_removes_it() {
    let mut s = sc(DROP);
    let w = &mut s.world;
    run(w, 60);
    let f = id(w, "floor");
    w.remove::<Collider>(f);
    run(w, 60);
    assert!(p(w, "ball").y > 50., "still held at {:?}", p(w, "ball"));
}

#[test]
fn reversed_clamp_is_an_error_not_a_panic() {
    if let Ok(mut s) = scene::load(
        "noir-scene 1\n[a]\nPosition x=0\nVelocity x=1\nClamp min_x=300 max_x=20\n",
        &reg(),
        0,
    ) {
        run(&mut s.world, 1);
    }
}

#[test]
fn point_probe_on_a_tile_edge_is_solid() {
    let d = std::env::temp_dir().join(format!("noir_bodies_tm_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("m.txt"), "====\n====\n====\n").unwrap();
    let mut s = sc("[m]\nPosition\nTilemap file=m.txt tile=8 solid==\n");
    noir_core::tilemap::read_files(&mut s.world, &d).unwrap();
    assert!(noir_core::tilemap::solid(&s.world, 12., 12., 0., 0.));
    assert!(
        noir_core::tilemap::solid(&s.world, 16., 12., 0., 0.),
        "x=16, deep inside solid"
    );
}

#[test]
fn tilemap_bom() {
    let d = std::env::temp_dir().join(format!("noir_bodies_bom_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("m.txt"), "\u{feff}=...\n=...\n").unwrap();
    let mut s = sc("[m]\nPosition\nTilemap file=m.txt tile=8 solid==\n");
    noir_core::tilemap::read_files(&mut s.world, &d).unwrap();
    assert!(
        noir_core::tilemap::solid(&s.world, 4., 4., 2., 2.),
        "row 0 is shifted right by one tile"
    );
}

#[test]
fn edits_to_body_and_collider_take_effect() {
    let mut s = sc(DROP);
    let w = &mut s.world;
    run(w, 90);
    let ball = id(w, "ball");
    w.insert(ball, Collider::ball(10.0));
    run(w, 90);
    assert!(
        (p(w, "ball").y - 15.0).abs() < 0.5,
        "a bigger ball rests higher: {:?}",
        p(w, "ball")
    );
    let floor = id(w, "floor");
    w.insert(
        floor,
        Collider {
            sensor: true,
            ..Collider::rect(100.0, 10.0)
        },
    );
    run(w, 60);
    assert!(
        p(w, "ball").y > 100.0,
        "a sensor floor lets go: {:?}",
        p(w, "ball")
    );
    w.insert(
        ball,
        Body {
            kind: BodyKind::Fixed,
            fixed_rotation: false,
        },
    );
    let at = p(w, "ball");
    run(w, 60);
    assert_eq!(p(w, "ball"), at, "a fixed ball stays");
}

#[test]
fn edits_to_3d_bodies_take_effect() {
    let mut s = sc(
        "[ball]\nTransform y=1\nBody\nCollider3d\n[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=10 h=1 d=10\n",
    );
    let w = &mut s.world;
    run(w, 60);
    let ball = id(w, "ball");
    let mut c = *w.get::<Collider3d>(ball).unwrap();
    c.shape = noir_physics::space3d::Shape3d::Ball { r: 1.5 };
    w.insert(ball, c);
    run(w, 120);
    let y = |w: &World| w.get::<Transform>(id(w, "ball")).unwrap().y;
    assert!((y(w) - 1.5).abs() < 0.05, "y={}", y(w));
}

#[test]
fn a_turned_scene_saves_and_loads_exactly() {
    let mut s = sc(
        "[ramp]\nPosition x=0 y=50\nAngle deg=30\nBody kind=fixed\nCollider w=200 h=10\n[box]\nPosition x=0 y=0\nAngle deg=17\nBody\nCollider w=10 h=10\n[bob]\nPosition x=-60 y=0\nAngle deg=40\nBody\nCollider w=8 h=8\nJoint kind=fixed to=box\n",
    );
    for f in (0..90).step_by(10) {
        let mut l = reload(&s).unwrap();
        for _ in 0..10 {
            run(&mut s.world, 1);
            run(&mut l.world, 1);
            for n in ["box", "bob"] {
                assert_eq!(p(&s.world, n), p(&l.world, n), "{n}, saved at frame {f}");
            }
        }
    }
}

#[test]
fn hit_sounds_pan_with_the_camera_and_view() {
    let scene = "[ball]\nPosition x=800 y=0\nBody\nCollider shape=ball r=5\nHitSound sound=hit\n[floor]\nPosition x=800 y=30\nBody kind=fixed\nCollider w=100 h=10\n";
    let pan = |head: &str, tail: &str| {
        let mut s = sc(&format!("{head}{scene}{tail}"));
        run(&mut s.world, 60);
        noir_core::audio::log(&s.world)[0].pan
    };
    assert_eq!(pan("", "[cam]\nCamera2d x=800\n"), 0.0);
    assert_eq!(pan("", "[cam]\nCamera2d x=720\n"), 0.5);
    assert_eq!(pan("view 1600 900\n", ""), 0.0);
}

#[test]
fn bad_physics_values_are_errors() {
    for bad in [
        "Collider w=0 h=5",
        "Collider w=5 h=-1",
        "Collider shape=ball r=0",
        "Collider w=5 h=5 density=0",
        "Collider w=5 h=5 friction=-1",
        "Collider3d w=-1",
        "Collider3d density=-2",
        "Tilemap file=m.txt tile=0",
    ] {
        assert!(
            scene::load(&format!("noir-scene 1\n[a]\n{bad}\n"), &reg(), 0).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn box_slides_over_flush_tiles() {
    for (tile, size) in [(16, 12), (8, 8), (32, 24)] {
        let mut t = String::new();
        for i in 0..60 {
            t += &format!(
                "[t{i}]\nPosition x={} y=100\nBody kind=fixed\nCollider w={tile} h={tile} friction=0\n",
                i * tile
            );
        }
        t += &format!(
            "[pl]\nPosition x=10 y={}\nBody fixed_rotation=true\nCollider w={size} h={size} friction=0\n",
            100 - tile / 2 - size / 2
        );
        let mut s = sc(&t);
        let w = &mut s.world;
        let e = id(w, "pl");
        for _ in 0..200 {
            let y = w.get::<Velocity>(e).map_or(0., |v| v.y);
            w.insert(e, Velocity { x: 100., y });
            run(w, 1);
        }
        assert!(
            p(w, "pl").x > 330.,
            "tile {tile} box {size}: expected x about 343, got {}",
            p(w, "pl").x
        );
    }
}

#[test]
fn cube_pushed_over_flush_tiles_3d() {
    let end = |tiles: bool| {
        let mut t = String::new();
        if tiles {
            for i in 0..30 {
                t += &format!("[t{i}]\nTransform x={i}\nBody kind=fixed\nCollider3d friction=0\n");
            }
        } else {
            t += "[t]\nTransform x=15\nBody kind=fixed\nCollider3d w=40 friction=0\n";
        }
        t += "[pl]\nTransform x=1.1 y=0.9\nBody fixed_rotation=true\nCollider3d w=0.8 h=0.8 d=0.8 friction=0\n[push]\nTransform x=0 y=1\nBody kind=kinematic\nCollider3d w=0.5 h=0.5 d=0.5 friction=0\n";
        let mut s = sc(&t);
        let w = &mut s.world;
        let e = id(w, "push");
        for i in 0..200 {
            w.insert(
                e,
                Transform {
                    x: 0.05 * i as f32,
                    y: 1.,
                    ..Transform::default()
                },
            );
            run(w, 1);
        }
        w.get::<Transform>(id(w, "pl")).unwrap().x
    };
    let (one, tiled) = (end(false), end(true));
    assert!(
        (one - tiled).abs() < 1.,
        "one floor: x={one}, flush tiles: x={tiled}"
    );
}

/// The corner rule for seams must not let a character sink through a real edge or wall.
#[test]
fn characters_still_hit_walls_and_ledges() {
    let mut s = sc(
        "[floor]\nPosition x=0 y=100\nBody kind=fixed\nCollider w=400 h=20 friction=0\n[wall]\nPosition x=60 y=80\nBody kind=fixed\nCollider w=10 h=40\n[step]\nPosition x=-60 y=88\nBody kind=fixed\nCollider w=10 h=4\n[pl]\nPosition x=0 y=84\nBody fixed_rotation=true\nCollider w=12 h=12 friction=0\n",
    );
    let w = &mut s.world;
    let e = id(w, "pl");
    for (vx, stop) in [(100.0, 49.0), (-100.0, -49.0)] {
        for _ in 0..120 {
            let y = w.get::<Velocity>(e).map_or(0.0, |v| v.y);
            w.insert(e, Velocity { x: vx, y });
            run(w, 1);
        }
        let at = p(w, "pl");
        assert!(
            (at.x - stop).abs() < 0.5 && (at.y - 84.0).abs() < 0.5,
            "{at:?}"
        );
    }
}

/// The highest places at the start and after a minute, and how long a swing takes, of what hangs at
/// (0, 0) and starts at `x`, `y`. `at` gives its place with y down.
fn swing(w: &mut World, x: f32, y: f32, at: impl Fn(&World) -> [f32; 2]) -> [f32; 3] {
    let (mut end, mut last, mut middle) = (f32::MAX, x, Vec::new());
    for frame in 1..=3600 {
        run(w, 1);
        let now = at(w);
        let far = now[0].hypot(now[1]);
        assert!(
            (far / x.hypot(y) - 1.0).abs() < 0.01,
            "{far} away in frame {frame}"
        );
        if last > 0.0 && now[0] <= 0.0 {
            middle.push(frame as f32 - now[0] / (now[0] - last));
        }
        last = now[0];
        if frame > 3300 {
            end = end.min(now[1]);
        }
    }
    let count = middle.len() - 1;
    [y, end, (middle[count] - middle[0]) / count as f32 / 60.0]
}

/// How long a swing of a ball takes, from the equation of a pendulum.
fn takes(length: f64, radius: f64, inertia: f64, gravity: f64, start: f64) -> f32 {
    let pull = gravity * length / (length * length + inertia * radius * radius);
    let (mut angle, mut speed, mut time) = (start, 0.0, 0.0);
    while angle > 0.0 {
        speed -= pull * angle.sin() * 1e-5;
        angle += speed * 1e-5;
        time += 1e-5;
    }
    (4.0 * time) as f32
}

#[test]
fn a_pendulum_keeps_its_swing() {
    for degrees in [15.0_f32, 60.0, 90.0, 140.0] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (x, y) = (100.0 * sin, 100.0 * cos);
        let mut s = sc(&format!(
            "gravity 0 600\n[peg]\nPosition\nBody kind=fixed\nCollider w=2 h=2\n\
             [bob]\nPosition x={x} y={y}\nBody\nCollider shape=ball r=5\nJoint to=peg x={} y={}\n",
            -x, -y
        ));
        let [start, end, time] = swing(&mut s.world, x, y, |w| [p(w, "bob").x, p(w, "bob").y]);
        assert!(
            (end - start).abs() < 2.0,
            "{degrees}: from {start} to {end}"
        );
        let right = takes(100.0, 5.0, 0.5, 600.0, f64::from(degrees.to_radians()));
        assert!(
            (time / right - 1.0).abs() < 0.01,
            "{degrees}: {time} and not {right}"
        );

        // The same in 3D, where y is up.
        for kind in ["ball", "revolute ax=0 ay=0 az=1"] {
            let mut s = sc(&format!(
                "[peg]\nTransform\nBody kind=fixed\nCollider3d w=0.1 h=0.1 d=0.1\n\
                 [bob]\nTransform x={} y={}\nBody\nCollider3d shape=ball r=0.2\nJoint3d kind={kind} to=peg x={} y={}\n",
                x / 50.0,
                -y / 50.0,
                -x / 50.0,
                y / 50.0
            ));
            let at = |w: &World| {
                let t = w.get::<Transform>(id(w, "bob")).unwrap();
                [t.x * 50.0, -t.y * 50.0]
            };
            let [start, end, _] = swing(&mut s.world, x, y, at);
            assert!(
                (end - start).abs() < 2.0,
                "{kind} {degrees}: from {start} to {end}"
            );
        }
    }
}

#[test]
fn a_pendulum_that_hits_something_slows_down() {
    let mut s = sc(
        "gravity 0 600\n[peg]\nPosition\nBody kind=fixed\nCollider w=2 h=2\n\
         [bob]\nPosition x=100\nBody\nCollider shape=ball r=5\nJoint to=peg x=-100\n\
         [wall]\nPosition x=-15 y=100\nBody kind=fixed\nCollider w=10 h=30\n",
    );
    run(&mut s.world, 600);
    let bob = p(&s.world, "bob");
    assert!(bob.y > 98.0 && bob.x.abs() < 10.0, "{bob:?}");
}

/// Of two things that touch, the higher bounce and the lower friction count, whoever has them.
#[test]
fn the_higher_bounce_and_the_lower_friction_count() {
    for (ball, wall) in [(1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let flat = format!(
            "gravity 0 0\n[ball]\nPosition\nVelocity x=120\nBody fixed_rotation=true\n\
             Collider shape=ball r=4 restitution={ball}\n\
             [wall]\nPosition x=50\nBody kind=fixed\nCollider w=10 h=80 restitution={wall}\n"
        );
        let mut w = sc(&flat).world;
        run(&mut w, 60);
        let v = w.get::<Velocity>(id(&w, "ball")).unwrap().x;
        assert!((-121.0..-118.0).contains(&v), "{ball} {wall}: {v}");
        let deep = format!(
            "gravity 0 0\n[ball]\nTransform\nVelocity3d x=6\nBody\n\
             Collider3d shape=ball r=0.5 restitution={ball}\n\
             [wall]\nTransform x=3\nBody kind=fixed\nCollider3d w=1 h=8 d=8 restitution={wall}\n"
        );
        let mut w = sc(&deep).world;
        run(&mut w, 60);
        let e = id(&w, "ball");
        let v = w.get::<noir_physics::space3d::Velocity3d>(e).unwrap().x;
        assert!((-6.1..-5.9).contains(&v), "3D {ball} {wall}: {v}");
    }
    // A hero who pushes against a wall in the air falls as if it weren't there.
    for (hero, wall) in [(0.0, 0.5), (0.5, 0.0), (0.0, 0.0)] {
        let text = format!(
            "gravity 0 600\n[hero]\nPosition y=0\nVelocity x=80\nBody fixed_rotation=true\n\
             Collider w=8 h=12 friction={hero}\n\
             [wall]\nPosition x=9.5 y=0\nBody kind=fixed\nCollider w=10 h=2000 friction={wall}\n"
        );
        let mut w = sc(&text).world;
        let e = id(&w, "hero");
        for _ in 0..60 {
            w.get_mut::<Velocity>(e).unwrap().x = 80.0;
            run(&mut w, 1);
        }
        let y = p(&w, "hero").y;
        assert!(y > 280.0, "{hero} {wall}: {y}");
    }
}

const FLOOR: &str = "[floor]\nPosition y=50\nBody kind=fixed\nCollider w=4000 h=100\n";

#[test]
fn tall_stacks_keep_their_height() {
    for (gravity, most) in [(600, 0.025), (1000, 0.05)] {
        let mut t = format!("gravity 0 {gravity}\n{FLOOR}");
        for i in 0..30 {
            let (x, y) = ((i % 3) as f32 * 0.4, -16.0 * i as f32 - 8.0);
            t += &format!("[b{i}]\nPosition x={x} y={y}\nBody\nCollider w=16 h=16\n");
        }
        let mut w = sc(&t).world;
        run(&mut w, 1200);
        let sank = (p(&w, "b29").y + 16.0 * 29.5) / (16.0 * 30.0);
        assert!(sank < most, "{gravity}: lost {:.1}%", sank * 100.0);
    }
}

#[test]
fn bodies_that_start_inside_each_other_part_gently() {
    let mut t = FLOOR.to_string();
    for i in 0..10 {
        t += &format!("[b{i}]\nPosition x={i} y=-10\nBody\nCollider w=20 h=20\n");
    }
    let mut w = sc(&t).world;
    let mut fastest = 0.0f32;
    for _ in 0..600 {
        run(&mut w, 1);
        for (_, v) in w.query::<Velocity>() {
            fastest = fastest.max(v.x.hypot(v.y));
        }
    }
    assert!(fastest < 50.0, "{fastest}");
    let mut xs: Vec<f32> = (0..10).map(|i| p(&w, &format!("b{i}")).x).collect();
    xs.sort_by(f32::total_cmp);
    assert!(xs.windows(2).all(|x| x[1] - x[0] > 19.0), "{xs:?}");
}

#[test]
fn a_fast_kinematic_body_pushes_what_it_meets() {
    for step in 0..10 {
        // It moves 50 a frame and is 4 thick, so most frames end before or after the ball.
        let x = -100 - 5 * step;
        let mut w = sc(&format!("gravity 0 0\n[bat]\nPosition x={x}\nVelocity x=3000\nBody kind=kinematic\nCollider w=4 h=60\n[ball]\nPosition\nBody\nCollider shape=ball r=5\n")).world;
        run(&mut w, 30);
        assert!(p(&w, "ball").x > p(&w, "bat").x, "2D from {x}");
        let x = -5.0 - 0.1 * step as f32;
        let mut w = sc(&format!("[bat]\nTransform x={x}\nVelocity3d x=60\nBody kind=kinematic\nCollider3d w=0.2 h=4 d=4\n[floor]\nTransform y=-0.7\nBody kind=fixed\nCollider3d w=500 h=1 d=50\n[ball]\nTransform\nBody\nCollider3d shape=ball r=0.2\n")).world;
        run(&mut w, 60);
        let x = |n| w.get::<Transform>(id(&w, n)).unwrap().x;
        assert!(x("ball") > x("bat"), "3D");
    }
}
