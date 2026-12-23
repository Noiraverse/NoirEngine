//! A game that never had a body skips physics. One that gets its first body late has to play as
//! if the steps before it had run.

use noir_core::World;
use noir_core::components::Position;
use noir_core::scene::{SceneComponent, from_pairs};
use noir_core::space::Transform;
use noir_physics::space3d::Collider3d;
use noir_physics::{Body, Collider, scene_schedule};

fn of<T: SceneComponent>(fields: &str) -> T {
    let pairs = fields
        .split_whitespace()
        .map(|f| f.split_once('=').unwrap());
    from_pairs(pairs.map(|(k, v)| (k.into(), v.into())).collect()).unwrap()
}

/// A floor and two boxes above it, in 2D and in 3D.
fn drop_things(w: &mut World) {
    let flat = [
        ("fixed", "x=0 y=50", "w=100 h=8"),
        ("dynamic", "x=1 y=28", "w=8 h=8"),
        ("dynamic", "x=2 y=16", "w=8 h=8"),
    ];
    for (kind, at, size) in flat {
        let e = w.spawn();
        w.insert(e, of::<Position>(at));
        w.insert(e, of::<Body>(&format!("kind={kind}")));
        w.insert(e, of::<Collider>(size));
    }
    let deep = [
        ("fixed", "x=0 y=0", "w=9 d=9"),
        ("dynamic", "x=0.1 y=1.5", "w=1"),
        ("dynamic", "x=0.2 y=3", "w=1"),
    ];
    for (kind, at, size) in deep {
        let e = w.spawn();
        w.insert(e, of::<Transform>(at));
        w.insert(e, of::<Body>(&format!("kind={kind}")));
        w.insert(e, of::<Collider3d>(size));
    }
}

#[test]
fn a_late_first_body_plays_the_same() {
    let schedule = scene_schedule();
    let run = |early: bool| {
        let mut w = World::new(1);
        let e = w.spawn();
        if early {
            // They're gone at once, but from then on both steps run.
            w.insert(e, of::<Body>(""));
            w.insert(e, of::<Collider>("w=1 h=1"));
            w.insert(e, of::<Collider3d>(""));
            w.remove::<Body>(e);
            w.remove::<Collider>(e);
            w.remove::<Collider3d>(e);
        }
        assert_eq!(w.knows::<Body>(), early);
        schedule.run_frames(&mut w, 50);
        drop_things(&mut w);
        let mut places = Vec::new();
        for _ in 0..200 {
            schedule.run_frame(&mut w);
            places.extend(w.query::<Position>().iter().map(|(_, p)| [p.x, p.y, 0.0]));
            places.extend(w.query::<Transform>().iter().map(|(_, t)| [t.x, t.y, t.z]));
        }
        places
    };
    let late = run(false);
    assert!(late == run(true), "the two games drifted apart");
    assert!(late[late.len() - 1][1] < 3.0, "nothing fell");
}
