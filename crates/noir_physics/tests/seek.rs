//! Many things with a `Seek` on one map.

use noir_core::components::Position;
use noir_core::tilemap::Tilemap;
use noir_core::{Rng, World};
use noir_physics::Collider;
use noir_physics::arcade::Seek;

/// A map of 100 x 100 tiles with random blocks, a hero in its middle and `n` seekers.
fn chase(n: usize) -> World {
    let mut r = noir_core::scene::Registry::new();
    noir_physics::register(&mut r);
    let mut w = noir_core::scene::load("noir-scene 1\n[hero]\nPosition x=404 y=404\n", &r, 0)
        .unwrap()
        .world;
    let mut rng = Rng::new(3);
    let free = |x: usize, y: usize| x.abs_diff(50) < 2 && y.abs_diff(50) < 2;
    let mut row = |y: usize| -> String {
        let tile = |x| match !free(x, y) && rng.next_f32() < 0.25 {
            true => '#',
            false => '.',
        };
        (0..100).map(tile).collect()
    };
    let rows: Vec<String> = (0..100).map(&mut row).collect();
    let mut map = Tilemap {
        tile: 8.0,
        solid: "#".into(),
        ..Default::default()
    };
    map.fill(&rows.join("\n"));
    let e = w.spawn();
    w.insert(e, Position { x: 0.0, y: 0.0 });
    w.insert(e, map);
    let mut left = n;
    while left > 0 {
        let [x, y] = [0, 1].map(|_| (rng.next_f32() * 100.0) as usize);
        if rows[y].as_bytes()[x] == b'#' {
            continue;
        }
        let e = w.spawn();
        let at = |i: usize| i as f32 * 8.0 + 4.0;
        w.insert(e, Position { x: at(x), y: at(y) });
        w.insert(e, Collider::rect(4.0, 4.0));
        let seek = Seek {
            target: "hero".into(),
            stop: 8.0,
            ..Default::default()
        };
        w.insert(e, seek);
        left -= 1;
    }
    w
}

/// They don't all look for a way in the same frame, which made a game stutter.
#[test]
fn many_seekers_take_turns() {
    let mut w = chase(60);
    let sched = noir_physics::scene_schedule();
    let mut most = 0;
    for frame in 0..60 {
        sched.run_frame(&mut w);
        let seekers = w.entities_with::<Seek>();
        let ticks = seekers.iter().map(|e| w.get::<Seek>(*e).unwrap());
        // Those that look for a way in the next frame.
        let due = ticks.filter(|s| s.tick == 0).count();
        most = most.max(due);
        assert!(frame > 0 || seekers.len() == 60);
    }
    assert!((1..=10).contains(&most), "{most} of 60 look at once");
}

/// Times it: `cargo test --release -p noir_physics --test seek -- --ignored --nocapture`.
#[test]
#[ignore = "it only prints times"]
fn how_long_many_seekers_take() {
    let mut w = chase(50);
    let sched = noir_physics::scene_schedule();
    let mut all = Vec::new();
    for _ in 0..600 {
        let t = std::time::Instant::now();
        sched.run_frame(&mut w);
        all.push(t.elapsed().as_secs_f64() * 1e3);
    }
    let first = all.remove(0);
    let mean = all.iter().sum::<f64>() / all.len() as f64;
    let worst = all.iter().copied().fold(0.0, f64::max);
    println!("first {first:.2} ms, then {mean:.3} ms on average, {worst:.2} at worst");
}
