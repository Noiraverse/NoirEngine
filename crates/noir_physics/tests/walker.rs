//! 3D joints and the walking character, run through the scene schedule.

use noir_core::input::Input;
use noir_core::scene::{self, Registry, Scene};
use noir_core::space::{Camera3d, Transform};
use noir_core::{Entity, World};
use noir_physics::joints3d::Joint3d;
use noir_physics::space3d;
use noir_physics::walker::Walker;

fn registry() -> Registry {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    r
}

fn load(text: &str) -> Scene {
    scene::load(&format!("noir-scene 1\n{text}"), &registry(), 0).unwrap()
}

fn id(w: &World, n: &str) -> Entity {
    scene::find(w, n).unwrap()
}

fn at(w: &World, n: &str) -> Transform {
    *w.get::<Transform>(id(w, n)).unwrap()
}

fn walker(w: &World) -> Walker {
    w.get::<Walker>(id(w, "me")).unwrap().clone()
}

/// Runs frames with these actions held down.
fn hold(w: &mut World, actions: &[&str], frames: u32) {
    let sched = noir_physics::scene_schedule();
    for _ in 0..frames {
        let was = w.resource::<Input>().cloned().unwrap_or_default();
        let mut now = Vec::new();
        for a in ["up", "down", "left", "right", "jump"] {
            match (was.held(a), actions.contains(&a)) {
                (false, true) => now.push(a.to_string()),
                (true, false) => now.push(format!("{a}:up")),
                _ => {}
            }
        }
        w.set_actions(now);
        sched.run_frame(w);
    }
}

fn go(w: &mut World, x: f32, z: f32) {
    let e = id(w, "me");
    let me = w.get_mut::<Walker>(e).unwrap();
    (me.go_x, me.go_z) = (x, z);
}

const FLOOR: &str = "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=60 h=1 d=60\n";
const ME: &str =
    "[me]\nTransform y=1\nBody kind=kinematic\nCollider3d shape=capsule r=0.3 h=1.8\nWalker\n";

#[test]
fn it_stands_walks_and_turns() {
    let mut s = load(&format!("{FLOOR}{ME}"));
    let w = &mut s.world;
    hold(w, &[], 60);
    assert!((at(w, "me").y - 0.9).abs() < 0.03, "{:?}", at(w, "me"));
    assert!(walker(w).grounded());
    // Without a camera, forward is -Z.
    hold(w, &["up"], 60);
    let t = at(w, "me");
    assert!((t.z + 4.0).abs() < 0.1 && t.x.abs() < 0.01, "{t:?}");
    assert!((t.yaw.abs() - 180.0).abs() < 0.5, "{t:?}");
    hold(w, &["up", "right"], 60);
    let mut u = at(w, "me");
    assert!(((u.x - t.x).hypot(u.z - t.z) - 4.0).abs() < 0.1, "{u:?}");
    // No frame stalls against the ground.
    for _ in 0..200 {
        hold(w, &["down", "left"], 1);
        let v = at(w, "me");
        assert!((v.x - u.x).hypot(v.z - u.z) > 0.06, "{u:?} {v:?}");
        u = v;
    }
}

#[test]
fn forward_is_away_from_the_camera() {
    let mut s = load(&format!("{FLOOR}{ME}[cam]\nCamera3d x=-9 y=5 z=0\n"));
    let w = &mut s.world;
    assert!(w.get::<Camera3d>(id(w, "cam")).is_some());
    hold(w, &["up"], 60);
    assert!(at(w, "me").x > 3.5, "{:?}", at(w, "me"));
    hold(w, &["right"], 60);
    assert!(at(w, "me").z > 3.5, "{:?}", at(w, "me"));
}

#[test]
fn walls_stop_it_and_steps_do_not() {
    let mut s = load(&format!(
        "{FLOOR}{ME}[s1]\nTransform x=2 y=0.1\nBody kind=fixed\nCollider3d w=1 h=0.2 d=9\n\
         [s2]\nTransform x=3.5 y=0.2\nBody kind=fixed\nCollider3d w=2 h=0.4 d=9\n\
         [wall]\nTransform x=5 y=1\nBody kind=fixed\nCollider3d w=1 h=5 d=9\n"
    ));
    let w = &mut s.world;
    hold(w, &[], 30);
    go(w, 1.0, 0.0);
    hold(w, &[], 120);
    let t = at(w, "me");
    assert!((t.y - 1.3).abs() < 0.05, "climbed both steps: {t:?}");
    assert!((t.x - 4.2).abs() < 0.05, "stopped at the wall: {t:?}");
    // Along the wall it slides.
    go(w, 1.0, 1.0);
    hold(w, &[], 30);
    assert!(at(w, "me").z > 1.0, "{:?}", at(w, "me"));
}

#[test]
fn it_climbs_gentle_slopes_only() {
    let climb = |deg: f32| {
        let mut s = load(&format!(
            "{FLOOR}{ME}[ramp]\nTransform x=6 roll={deg}\nBody kind=fixed\nCollider3d w=12 h=0.5 d=9\n"
        ));
        let w = &mut s.world;
        hold(w, &[], 30);
        go(w, 1.0, 0.0);
        hold(w, &[], 120);
        at(w, "me")
    };
    let (easy, steep) = (climb(25.0), climb(65.0));
    assert!(easy.y > 1.7, "{easy:?}");
    assert!(steep.y < 1.6, "{steep:?}");
}

#[test]
fn it_jumps_once_a_press_and_short_when_let_go() {
    let peak = |held: u32| {
        let mut s = load(&format!("{FLOOR}{ME}"));
        let w = &mut s.world;
        hold(w, &[], 60);
        let (mut top, mut landings, mut up) = (0.0f32, 0, false);
        for f in 0..120 {
            hold(w, if f < held { &["jump"] } else { &[] }, 1);
            top = top.max(at(w, "me").y - 0.9);
            let now = !walker(w).grounded();
            landings += u32::from(up && !now);
            up = now;
        }
        assert_eq!(landings, 1);
        top
    };
    let (long, short) = (peak(120), peak(2));
    assert!((long - 1.0).abs() < 0.1, "{long}"); // 6² / (2 · 18)
    assert!(short < 0.5 && short > 0.1, "{short}");
}

#[test]
fn a_ceiling_ends_the_jump() {
    let mut s = load(&format!(
        "{FLOOR}{ME}[roof]\nTransform y=2.6\nBody kind=fixed\nCollider3d w=9 h=1 d=9\n"
    ));
    let w = &mut s.world;
    hold(w, &[], 60);
    hold(w, &["jump"], 12);
    assert!(at(w, "me").y < 1.21, "{:?}", at(w, "me"));
    assert!(walker(w).vy <= 0.0, "{:?}", walker(w));
}

#[test]
fn it_rides_platforms() {
    for y in [0.5, -0.5, 0.0] {
        let mut s = load(&format!(
            "{ME}[lift]\nTransform y=-0.5\nBody kind=kinematic\nCollider3d w=6 h=1 d=6\n\
             Velocity3d x=1.5 y={y}\n[rail]\nTransform x=9 y=1\nBody kind=fixed\nCollider3d w=0.1 h=9 d=9\n"
        ));
        let w = &mut s.world;
        hold(w, &[], 60);
        let (me, lift) = (at(w, "me"), at(w, "lift"));
        let start = me.x - lift.x;
        hold(w, &[], 180);
        let (me, lift) = (at(w, "me"), at(w, "lift"));
        assert!((me.y - lift.y - 1.4).abs() < 0.05, "{y}: {me:?} {lift:?}");
        assert!((me.x - lift.x - start).abs() < 0.05, "{y}: {me:?} {lift:?}");
        // Something in the way holds it back while the platform goes on.
        hold(w, &[], 300);
        assert!(
            (at(w, "me").x - 8.65).abs() < 0.05,
            "{y}: {:?}",
            at(w, "me")
        );
    }
}

#[test]
fn it_shoves_crates() {
    let mut s = load(&format!(
        "{FLOOR}{ME}[crate]\nTransform x=1.5 y=0.5\nBody\nCollider3d density=0.3\n"
    ));
    let w = &mut s.world;
    hold(w, &[], 30);
    go(w, 1.0, 0.0);
    hold(w, &[], 90);
    assert!(at(w, "crate").x > 2.5, "{:?}", at(w, "crate"));
    assert!(at(w, "me").x < at(w, "crate").x, "{:?}", at(w, "me"));
}

const JOINTS: &str = "\
[post]\nTransform y=3\nBody kind=fixed\nCollider3d w=0.2 h=6 d=0.2\n\
[door]\nTransform x=0.7 y=1.2\nBody\nCollider3d w=1 h=2 d=0.1\nJoint3d to=post x=-0.6 max=90\n\
[lamp]\nTransform x=1 y=5.8\nBody\nCollider3d shape=ball r=0.2\nJoint3d kind=ball to=post x=-1\n\
[drawer]\nTransform y=1 z=2 yaw=30\nBody\nCollider3d\nJoint3d kind=prismatic to=post ay=1 min=-0.5\n\
[sign]\nTransform y=2 z=-1 yaw=40\nBody\nCollider3d w=0.5 h=0.5 d=0.1\nJoint3d kind=fixed to=post\n";

#[test]
fn joints_hold_what_they_should() {
    let mut s = load(JOINTS);
    let w = &mut s.world;
    hold(w, &[], 1);
    let door = id(w, "door");
    space3d::push(w, door, [0.0, 0.0, -2.0]);
    let mut widest = 0.0f32;
    for _ in 0..300 {
        hold(w, &[], 1);
        let (d, l) = (at(w, "door"), at(w, "lamp"));
        widest = widest.max(d.yaw);
        assert!(d.yaw > -3.0 && d.yaw < 93.0, "inside its limits: {d:?}");
        assert!((d.y - 1.2).abs() < 0.02 && d.pitch.abs() < 1.0, "{d:?}");
        let r = (l.x.powi(2) + (l.y - 5.8).powi(2) + l.z.powi(2)).sqrt();
        assert!((r - 1.0).abs() < 0.02, "the lamp hangs on: {l:?}");
    }
    assert!(widest > 80.0, "the door swung open: {widest}");
    assert!(at(w, "lamp").y < 5.7, "{:?}", at(w, "lamp"));
    let (d, g) = (at(w, "drawer"), at(w, "sign"));
    assert!(
        (d.y - 0.5).abs() < 0.02 && (d.yaw - 30.0).abs() < 0.5,
        "{d:?}"
    );
    assert!(
        (g.y - 2.0).abs() < 0.02 && (g.yaw - 40.0).abs() < 0.5,
        "{g:?}"
    );
    let sign = id(w, "sign");
    w.remove::<Joint3d>(sign);
    hold(w, &[], 30);
    assert!(at(w, "sign").y < 1.5, "let go: {:?}", at(w, "sign"));
}

#[test]
fn saves_and_reruns_play_on_the_same() {
    let text = format!("{FLOOR}{ME}{JOINTS}[box]\nTransform z=-3 y=0.5\nBody\nCollider3d\n");
    let r = registry();
    let play = |w: &mut World, f: u32| {
        let keys: &[&str] = match f % 90 {
            0..30 => &["up"],
            30..50 => &["up", "jump"],
            _ => &["right"],
        };
        hold(w, keys, 1);
        w.state_hash()
    };
    let (mut a, mut again) = (load(&text), load(&text));
    for f in 0..140 {
        assert_eq!(play(&mut a.world, f), play(&mut again.world, f), "{f}");
    }
    let saved = scene::save_game(&a, &r);
    let mut b = scene::load(&saved, &r, 0).unwrap();
    for f in 140..500 {
        assert_eq!(play(&mut a.world, f), play(&mut b.world, f), "frame {f}");
    }
    // The loaded joints are the same ones, so they can still be taken off.
    let lamp = id(&b.world, "lamp");
    b.world.remove::<Joint3d>(lamp);
    hold(&mut b.world, &[], 120);
    assert!(at(&b.world, "lamp").y < 1.0, "{:?}", at(&b.world, "lamp"));
}

#[test]
fn scene_lines_round_trip_and_reject_nonsense() {
    let r = registry();
    let s = load(&format!("{JOINTS}{ME}"));
    let out = scene::save(&s, &r);
    assert_eq!(scene::save(&scene::load(&out, &r, 0).unwrap(), &r), out);
    for bad in [
        "Joint3d to=a kind=rope",
        "Joint3d to=a ax=0",
        "Joint3d",
        "Collider3d shape=capsule r=1 h=1",
    ] {
        assert!(
            scene::load(&format!("noir-scene 1\n[a]\n{bad}\n"), &r, 0).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn it_gets_out_of_what_it_starts_in() {
    let start = |x: f32, y: f32, z: f32| {
        let mut s = load(&format!(
            "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=40 h=1 d=40\n\
             [wall]\nTransform x=2 y=1.5\nBody kind=fixed\nCollider3d w=1 h=3 d=10\n\
             [side]\nTransform x=0 y=1.5 z=-4\nBody kind=fixed\nCollider3d w=4 h=3 d=1\n\
             [me]\nTransform x={x} y={y} z={z}\nBody kind=kinematic\nCollider3d shape=capsule r=0.3 h=1.6\nWalker\n"
        ));
        go(&mut s.world, 0.0, 0.0);
        hold(&mut s.world, &[], 90);
        let me = at(&s.world, "me");
        assert!((me.y - 0.81).abs() < 0.02, "it stands on the floor: {me:?}");
        assert!(walker(&s.world).grounded());
        (me, s)
    };
    // In a wall, on its left and on its right half.
    let (me, mut s) = start(1.8, 0.8, 0.0);
    assert!((me.x - 1.19).abs() < 0.02 && me.z.abs() < 0.01, "{me:?}");
    go(&mut s.world, -1.0, 0.0);
    hold(&mut s.world, &[], 30);
    assert!(at(&s.world, "me").x < -0.5, "it walks away");
    assert!((start(2.3, 0.8, 0.0).0.x - 2.81).abs() < 0.02);
    // In the corner of two walls, and in the floor.
    let (me, _) = start(1.4, 0.8, -3.3);
    assert!(me.x < 1.21 && me.z > -3.21, "{me:?}");
    let (me, _) = start(-5.0, 0.5, 5.0);
    assert_eq!((me.x, me.z), (-5.0, 5.0));
}

/// Under a lift, or in a block on the floor, the nearest way out is down. It has to stay above
/// the floor, whatever that is made of.
#[test]
fn nothing_pushes_it_through_the_floor() {
    let player = "Body kind=kinematic\nCollider3d shape=capsule r=0.3 h=1.8\nWalker\n";
    let floors = [
        "Transform y=-0.5\nBody kind=fixed\nCollider3d w=20 h=1 d=20\n".to_string(),
        "Transform y=-0.05\nBody kind=fixed\nCollider3d w=20 h=0.1 d=20\n".to_string(),
    ];
    for floor in floors {
        for x in [0.0, 0.7, 1.3] {
            // The lift comes down until it rests on the floor.
            let mut s = load(&format!(
                "[floor]\n{floor}[lift]\nTransform y=3\nBody kind=kinematic\nVelocity3d y=-3\n\
                 Collider3d w=3 h=1 d=3\n[me]\nTransform x={x} y=0.92\n{player}"
            ));
            for _ in 0..240 {
                hold(&mut s.world, &[], 1);
                if at(&s.world, "lift").y <= 0.55 {
                    let lift = noir_core::scene::find(&s.world, "lift").unwrap();
                    s.world.insert(lift, space3d::Velocity3d::default());
                }
                let me = at(&s.world, "me");
                assert!(me.y > 0.3, "it fell through the floor: {me:?}");
            }
            let start = load(&format!(
                "[floor]\n{floor}[block]\nTransform y=0.5\nBody kind=kinematic\n\
                 Collider3d w=3 h=1 d=3\n[me]\nTransform x={x} y=0.3\n{player}"
            ));
            let mut s = start;
            hold(&mut s.world, &[], 240);
            let me = at(&s.world, "me");
            assert!(me.y > 0.3, "it fell through the floor: {me:?}");
        }
    }
}

/// Between a block and a wall with no room left, it stays on its side of the wall.
#[test]
fn nothing_presses_it_through_a_wall() {
    for (thick, speed) in [0.1, 0.3, 0.5, 1.0]
        .into_iter()
        .flat_map(|t| [1.0, 3.0, 12.0].map(|v| (t, v)))
    {
        let mut s = load(&format!(
            "[floor]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=40 h=1 d=20\n\
             [wall]\nTransform x={} y=1.5\nBody kind=fixed\nCollider3d w={thick} h=3 d=20\n\
             [push]\nTransform x=-3 y=1.5\nBody kind=kinematic\nVelocity3d x={speed}\nCollider3d w=1 h=3 d=3\n\
             [me]\nTransform y=1\nBody kind=kinematic\nCollider3d shape=capsule r=0.3 h=1.8\nWalker\n",
            1.95 + thick / 2.0
        ));
        let push = noir_core::scene::find(&s.world, "push").unwrap();
        for _ in 0..360 {
            hold(&mut s.world, &[], 1);
            if at(&s.world, "push").x >= 1.4 {
                s.world.insert(push, space3d::Velocity3d::default());
            }
            let me = at(&s.world, "me");
            assert!(me.x < 1.95 && me.y > 0.3, "{thick} {speed}: {me:?}");
        }
        // Once there is room again, it can walk away.
        s.world.insert(
            push,
            space3d::Velocity3d {
                x: -3.0,
                ..Default::default()
            },
        );
        hold(&mut s.world, &[], 60);
        go(&mut s.world, -1.0, 0.0);
        hold(&mut s.world, &[], 30);
        assert!(
            at(&s.world, "me").x < 1.0,
            "{thick} {speed}: {:?}",
            at(&s.world, "me")
        );
    }
}

/// Blocks of all sizes come from everywhere, also into the floor and against a wall.
#[test]
fn moving_blocks_never_push_it_below_the_floor() {
    let mut seed = 7u32;
    let mut pick = |from: f32, to: f32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        from + (to - from) * (seed >> 8) as f32 / 16_777_216.0
    };
    for n in 0..400 {
        let mut text = String::from(
            "[floor]\nTransform y=-0.25\nBody kind=fixed\nCollider3d w=60 h=0.5 d=60\n\
             [wall]\nTransform x=1.5 y=1.5\nBody kind=fixed\nCollider3d w=0.4 h=3 d=20\n",
        );
        for i in 0..2 {
            let [w, h, d] = [0.0; 3].map(|_| pick(0.2, 4.0));
            let from = [pick(-3.0, 3.0), pick(0.0, 5.0), pick(-3.0, 3.0)];
            let by = [pick(-3.0, 3.0), pick(-6.0, 1.0), pick(-3.0, 3.0)];
            text += &format!(
                "[block{i}]\nTransform x={} y={} z={}\nBody kind=kinematic\nCollider3d w={w} h={h} d={d}\n\
                 Velocity3d x={} y={} z={}\n",
                from[0], from[1], from[2], by[0], by[1], by[2]
            );
        }
        text += "[me]\nTransform y=0.92\nBody kind=kinematic\nCollider3d shape=capsule r=0.3 h=1.8\nWalker\n";
        let mut s = load(&text);
        let keys: &[&str] = [&[][..], &["up"], &["right"], &["left", "jump"]][n % 4];
        for _ in 0..180 {
            hold(&mut s.world, keys, 1);
            let me = at(&s.world, "me");
            assert!(me.y > 0.0, "{n}: {me:?}\n{text}");
        }
    }
}
