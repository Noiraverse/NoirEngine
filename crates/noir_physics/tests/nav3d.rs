//! Walkers with a `Seek` find their way in 3D.

use noir_core::Rng;
use noir_core::World;
use noir_core::scene::{Registry, find, load};
use noir_core::space::Transform;
use noir_physics::arcade::Seek;
use noir_physics::nav3d::{Way, way};
use noir_physics::walker::Walker;

const ACTORS: &str = "[cat]\nTransform x=-8 y=0.9\nBody kind=kinematic\n\
     Collider3d shape=capsule r=0.3 h=1.8\nWalker speed=5\nSeek target=mouse stop=0.8\n\
     [mouse]\nTransform x=8 y=0.9\n";

fn scene(ground: &str) -> World {
    let mut r = Registry::new();
    noir_physics::register(&mut r);
    let text = format!(
        "noir-scene 1\n[ground]\nTransform y=-0.5\nBody kind=fixed\nCollider3d w=30 h=1 d=30\n{ACTORS}{ground}"
    );
    load(&text, &r, 0).unwrap().world
}

fn solid(id: &str, place: &str, size: &str) -> String {
    format!("[{id}]\nTransform {place}\nBody kind=fixed\nCollider3d {size}\n")
}

fn at(w: &World, id: &str) -> [f32; 3] {
    let t = w.get::<Transform>(find(w, id).unwrap()).unwrap();
    [t.x, t.y, t.z]
}

fn apart(w: &World) -> f32 {
    let (a, b) = (at(w, "cat"), at(w, "mouse"));
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// Walks for so many frames, and stops when it's there.
fn walk(w: &mut World, frames: u32) -> u32 {
    let sched = noir_physics::scene_schedule();
    for n in 0..frames {
        if apart(w) <= 0.85 {
            return n;
        }
        sched.run_frame(w);
    }
    frames
}

fn found(w: &mut World) -> Option<Way> {
    let (cat, mouse) = (find(w, "cat").unwrap(), find(w, "mouse").unwrap());
    way(w, cat, mouse)
}

#[test]
fn it_walks_straight_or_around_a_wall() {
    let mut w = scene("");
    let way = found(&mut w).unwrap();
    assert!(way.whole && way.points.len() == 1, "{way:?}");
    let n = walk(&mut w, 400);
    assert!((170..200).contains(&n), "{n}: {:?}", at(&w, "cat"));

    // A wall across, with a gap 1 m wide at one end.
    let wall = solid("wall", "y=1 z=-1", "w=0.3 h=2 d=28");
    let mut w = scene(&wall);
    let way = found(&mut w).unwrap();
    assert!(way.whole && way.points.len() <= 4, "{way:?}");
    let n = walk(&mut w, 700);
    assert!(n < 480, "{n}: {:?} {way:?}", at(&w, "cat"));
}

#[test]
fn it_climbs_slopes_and_stairs_but_no_ledges() {
    let high = solid("top", "x=8 y=1", "w=6 h=2 d=6");
    // Nothing leads up: it goes as near as it gets, and says so.
    let mut w = scene(&high);
    let mouse = find(&w, "mouse").unwrap();
    w.get_mut::<Transform>(mouse).unwrap().y = 2.9;
    let way = found(&mut w).unwrap();
    assert!(!way.whole, "{way:?}");
    walk(&mut w, 400);
    let cat = find(&w, "cat").unwrap();
    assert!(w.get::<Seek>(cat).unwrap().stuck);
    let p = at(&w, "cat");
    assert!(p[0] > 3.0 && p[1] < 1.0, "{p:?}");

    // A ramp at the back: 2 m up over 4 m.
    let ramp = solid("ramp", "x=8 y=0.9 z=-4.9 pitch=-26.565", "w=2 h=0.2 d=4.47");
    // Stairs at the front, each 0.25 m high.
    let stairs: String = (0..8)
        .map(|i| {
            let h = 2.0 - i as f32 * 0.25;
            let place = format!("x=8 y={} z={}", h / 2.0, 3.2 + i as f32 * 0.4);
            solid(&format!("s{i}"), &place, &format!("w=2 h={h} d=0.4"))
        })
        .collect();
    for (what, up) in [("ramp", ramp), ("stairs", stairs)] {
        let mut w = scene(&format!("{high}{up}"));
        let mouse = find(&w, "mouse").unwrap();
        w.get_mut::<Transform>(mouse).unwrap().y = 2.9;
        let way = found(&mut w).unwrap();
        assert!(way.whole, "{what}: {way:?}");
        let n = walk(&mut w, 900);
        assert!(n < 700, "{what} {n}: {:?} {way:?}", at(&w, "cat"));
    }
}

#[test]
fn it_picks_the_floor_and_the_gap_that_it_fits() {
    // The mouse is under a roof that is too low on one side.
    let house = [
        solid("roof", "x=8 y=2.1", "w=6 h=0.2 d=6"),
        solid("low", "x=8 y=1.5 z=-1.5", "w=6 h=1 d=3"),
        solid("back", "x=11 y=1 z=1.5", "w=0.2 h=2 d=3"),
        solid("side", "x=5 y=1 z=1.5", "w=0.2 h=2 d=3"),
    ]
    .concat();
    let mut w = scene(&house);
    let mouse = find(&w, "mouse").unwrap();
    w.get_mut::<Transform>(mouse).unwrap().z = 1.5;
    let way = found(&mut w).unwrap();
    assert!(
        way.whole && way.points.iter().all(|p| p[1] < 0.1),
        "{way:?}"
    );
    assert!(walk(&mut w, 900) < 500, "{:?} {way:?}", at(&w, "cat"));

    // A gap of 1 m lets it through, and one of 0.5 m doesn't.
    for (gap, fits) in [(1.0, true), (0.5, false)] {
        let far = 7.5 + gap / 2.0;
        let walls = [
            solid("a", &format!("y=1 z={far}"), "w=0.3 h=2 d=15"),
            solid("b", &format!("y=1 z=-{far}"), "w=0.3 h=2 d=15"),
        ]
        .concat();
        let mut w = scene(&walls);
        let way = found(&mut w).unwrap();
        assert_eq!(way.whole, fits, "{gap}: {way:?}");
    }
}

#[test]
fn a_door_that_opens_counts_at_once() {
    let walls = [
        solid("a", "y=1 z=8", "w=0.3 h=2 d=14"),
        solid("b", "y=1 z=-8", "w=0.3 h=2 d=14"),
        solid("door", "y=1", "w=0.3 h=2 d=2"),
    ]
    .concat();
    let mut w = scene(&walls);
    assert!(walk(&mut w, 300) == 300 && at(&w, "cat")[0] < 0.0);
    let door = find(&w, "door").unwrap();
    w.despawn(door);
    assert!(walk(&mut w, 400) < 300, "{:?}", at(&w, "cat"));
}

type Block = ([f32; 2], [f32; 2], (f32, f32));

/// Whether a circle gets from the cat to the mouse, on a grid of 10 cm. Each block has a middle,
/// half its size and the sine and cosine of its turn.
fn flood(blocks: &[Block], r: f32) -> bool {
    const N: usize = 290;
    let spot = |i: usize| [(i % N) as f32 * 0.1 - 14.5, (i / N) as f32 * 0.1 - 14.5];
    let free = |i: usize| {
        let p = spot(i);
        blocks.iter().all(|(at, half, (sin, cos))| {
            let (x, z) = (p[0] - at[0], p[1] - at[1]);
            let off = [x * cos - z * sin, x * sin + z * cos];
            let out = [0, 1].map(|k| (off[k].abs() - half[k]).max(0.0));
            out[0].hypot(out[1]) > r
        })
    };
    let index = |x: f32| ((x + 14.5) * 10.0).round() as usize + 145 * N;
    let (mut seen, mut next) = (vec![false; N * N], vec![index(-8.0)]);
    while let Some(i) = next.pop() {
        if std::mem::replace(&mut seen[i], true) || !free(i) {
            continue;
        }
        if i == index(8.0) {
            return true;
        }
        let (x, z) = (i % N, i / N);
        let around = [(x > 0, 1), (z > 0, N)];
        next.extend(around.iter().filter(|(ok, _)| *ok).map(|(_, d)| i - d));
        next.extend((x + 1 < N).then_some(i + 1));
        next.extend((z + 1 < N).then_some(i + N));
    }
    false
}

/// Among random blocks, a way that is said to be whole can be walked, and there is one whenever
/// a walker that is a bit wider would get through.
#[test]
fn whole_ways_can_be_walked() {
    let mut rng = Rng::new(8);
    let (mut whole, mut none) = (0, 0);
    let mut wrong = Vec::new();
    for round in 0..60 {
        let (mut text, mut blocks) = (String::new(), Vec::new());
        for i in 0..55 {
            let mut n = |low: f32, high: f32| low + (high - low) * rng.next_f32();
            let (x, z) = (n(-6.5, 6.5), n(-14.5, 14.5));
            let (wide, deep, yaw) = (n(0.2, 5.0), n(0.2, 5.0), n(0.0, 90.0));
            text += &solid(
                &format!("b{i}"),
                &format!("x={x} y=1 z={z} yaw={yaw}"),
                &format!("w={wide} h=2 d={deep}"),
            );
            blocks.push(([x, z], [wide / 2.0, deep / 2.0], yaw.to_radians().sin_cos()));
        }
        let mut w = scene(&text);
        // At times one of the two is inside of a block.
        let Some(way) = found(&mut w) else { continue };
        // The same without what an earlier search has kept.
        assert_eq!(Some(&way), found(&mut w).as_ref());
        if !way.whole {
            none += 1;
            if flood(&blocks, 0.45) {
                wrong.push(format!("{round}: missed a way"));
            }
            continue;
        }
        whole += 1;
        if walk(&mut w, 1500) == 1500 {
            wrong.push(format!("{round}: stuck at {:?} on {way:?}", at(&w, "cat")));
        }
    }
    assert!(whole > 10 && none > 10, "{whole} {none}");
    assert!(wrong.is_empty(), "{whole} whole, {none} not: {wrong:#?}");
}

/// The same over hills of tilted slabs and low steps.
#[test]
fn ways_over_rough_ground_can_be_walked() {
    let mut rng = Rng::new(4);
    let mut whole = 0;
    let mut wrong = Vec::new();
    for round in 0..60 {
        let mut text = String::new();
        for i in 0..40 {
            let mut n = |low: f32, high: f32| low + (high - low) * rng.next_f32();
            let (x, z, y) = (n(-6.0, 6.0), n(-14.0, 14.0), n(-0.3, 0.6));
            let (wide, high, deep) = (n(1.0, 8.0), n(0.2, 1.0), n(1.0, 8.0));
            let (yaw, pitch) = (n(0.0, 360.0), n(-50.0, 50.0));
            text += &solid(
                &format!("b{i}"),
                &format!("x={x} y={y} z={z} yaw={yaw} pitch={pitch}"),
                &format!("w={wide} h={high} d={deep}"),
            );
        }
        let mut w = scene(&text);
        // At times one of the two is inside of a block.
        let Some(way) = found(&mut w) else { continue };
        if way.whole {
            whole += 1;
            walk(&mut w, 1800);
            // The mouse can be under what the cat stands on.
            let (a, b) = (at(&w, "cat"), at(&w, "mouse"));
            if (a[0] - b[0]).hypot(a[2] - b[2]) > 0.85 {
                wrong.push(format!("{round}: stuck at {:?} on {way:?}", at(&w, "cat")));
            }
        }
    }
    assert!(whole > 30, "{whole}");
    // Now and then the edge of a tilted slab holds it up.
    assert!(wrong.len() <= 2, "{whole} whole: {wrong:#?}");
}

#[test]
#[ignore = "prints times"]
fn how_long_a_search_takes() {
    for (what, blocks) in [("open", 0), ("a maze", 14)] {
        // Walls across, with the gap at one end and then the other.
        let text: String = (0..blocks)
            .map(|i| {
                let (x, z) = (i as f32 - 6.5, if i % 2 == 0 { 1.0 } else { -1.0 });
                solid(
                    &format!("b{i}"),
                    &format!("x={x} y=1 z={z}"),
                    "w=0.2 h=2 d=28",
                )
            })
            .collect();
        let mut w = scene(&text);
        for part in ["first", "again"] {
            let start = std::time::Instant::now();
            let way = found(&mut w).unwrap();
            let (n, whole) = (way.points.len(), way.whole);
            println!("{what}, {part}: {:?}, {n} points, {whole}", start.elapsed());
        }
    }
    // The mouse on a pillar, and then in a closed yard that is large.
    let yard = [
        ("x=8 y=1.5", "w=3 h=3 d=3", 3.9),
        ("y=1", "w=0.3 h=2 d=30", 0.9),
    ];
    for (place, size, y) in yard {
        let mut w = scene(&solid("b", place, size));
        let mouse = find(&w, "mouse").unwrap();
        w.get_mut::<Transform>(mouse).unwrap().y = y;
        for part in ["first", "again"] {
            let start = std::time::Instant::now();
            let whole = found(&mut w).unwrap().whole;
            println!("no way, {part}: {:?}, {whole}", start.elapsed());
        }
    }
}

#[test]
fn odd_scenes_do_no_harm() {
    let mut w = scene(&solid(
        "tilted",
        "x=2 y=1 roll=90",
        "shape=capsule r=0.5 h=3",
    ));
    let (cat, mouse) = (find(&w, "cat").unwrap(), find(&w, "mouse").unwrap());
    for (x, y, z) in [
        (f32::NAN, 0.0, 0.0),
        (1e30, 0.0, 0.0),
        (500.0, 0.0, 0.0),
        (2.0, -50.0, 0.0),
        (2.0, 1.0, 0.0),
    ] {
        w.insert(
            mouse,
            Transform {
                x,
                y,
                z,
                ..Default::default()
            },
        );
        noir_physics::scene_schedule().run_frames(&mut w, 40);
        let p = at(&w, "cat");
        assert!(p.iter().all(|v| v.is_finite()), "{x} {y} {z}: {p:?}");
    }
    for (speed, step, slope) in [(0.0, 0.3, 45.0), (5.0, f32::NAN, 45.0), (5.0, -1.0, 400.0)] {
        let walker = w.get_mut::<Walker>(cat).unwrap();
        (walker.speed, walker.step, walker.slope) = (speed, step, slope);
        found(&mut w);
    }
}
