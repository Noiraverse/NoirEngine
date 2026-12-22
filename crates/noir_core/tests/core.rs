use noir_core::sample::{self, Position, Velocity};
use noir_core::{Component, World};

#[test]
fn same_seed_and_frames_give_identical_hash() {
    let a = sample::run(42, 600);
    let b = sample::run(42, 600);
    assert_eq!(a.dump(), b.dump());
    assert_eq!(a.state_hash(), b.state_hash());
}

#[test]
fn different_seed_gives_different_hash() {
    assert_ne!(
        sample::run(42, 600).state_hash(),
        sample::run(43, 600).state_hash()
    );
}

#[test]
fn entities_stay_inside_bounds() {
    let w = sample::run(7, 2000);
    for (_, p) in w.query::<Position>() {
        assert!((0.0..=sample::BOUNDS.0).contains(&p.x), "{p:?}");
        assert!((0.0..=sample::BOUNDS.1).contains(&p.y), "{p:?}");
    }
    assert_eq!(w.frame(), 2000);
}

#[test]
fn despawn_bumps_generation_and_reuses_index() {
    let mut w = World::new(0);
    let a = w.spawn();
    w.insert(a, Position { x: 1.0, y: 2.0 });
    assert!(w.despawn(a));
    assert!(!w.is_alive(a));
    assert!(!w.despawn(a), "despawning a stale handle is a no-op");
    assert!(w.get::<Position>(a).is_none());

    let b = w.spawn();
    assert_eq!(b.index(), a.index());
    assert_eq!(b.generation(), a.generation() + 1);
    assert!(w.is_alive(b));
    assert!(!w.is_alive(a), "old handle stays dead after reuse");
    assert!(
        w.get::<Position>(b).is_none(),
        "components do not leak to reuse"
    );
}

#[test]
fn query_returns_only_matching_entities_sorted() {
    let mut w = World::new(0);
    let e0 = w.spawn();
    let e1 = w.spawn();
    let e2 = w.spawn();
    w.insert(e2, Velocity { x: 2.0, y: 0.0 });
    w.insert(e0, Velocity { x: 0.0, y: 0.0 });
    w.insert(e1, Position { x: 0.0, y: 0.0 });

    let q = w.query::<Velocity>();
    assert_eq!(q.iter().map(|(e, _)| *e).collect::<Vec<_>>(), [e0, e2]);
    assert_eq!(q[1].1.x, 2.0);

    w.despawn(e0);
    assert_eq!(w.entities_with::<Velocity>(), [e2]);
    assert_eq!(w.remove::<Velocity>(e2), Some(Velocity { x: 2.0, y: 0.0 }));
    assert!(w.query::<Velocity>().is_empty());
}

#[test]
fn dump_is_sorted_and_independent_of_insert_order() {
    #[derive(Debug)]
    struct Tag;
    impl Component for Tag {
        const NAME: &'static str = "Tag";
    }

    let build = |tag_first: bool| {
        let mut w = World::new(5);
        let e = w.spawn();
        if tag_first {
            w.insert(e, Tag);
            w.insert(e, Position { x: 1.0, y: 1.0 });
        } else {
            w.insert(e, Position { x: 1.0, y: 1.0 });
            w.insert(e, Tag);
        }
        w
    };
    let (a, b) = (build(true), build(false));
    assert_eq!(a.dump(), b.dump());
    assert_eq!(
        a.dump(),
        "frame 0\nseed 5\nrng b5c36d161c2f47c3 b47c73972972b7b7\nentity 0v0\n  Position Position { x: 1.0, y: 1.0 }\n  Tag Tag\n"
    );
}

#[test]
fn join_mut_visits_exactly_the_entities_with_both() {
    let mut w = World::new(0);
    let mut both = Vec::new();
    for i in 0..50 {
        let e = w.spawn();
        if i % 2 == 0 {
            w.insert(
                e,
                Position {
                    x: i as f32,
                    y: 0.0,
                },
            );
        }
        if i % 3 == 0 {
            w.insert(e, Velocity { x: 1.0, y: 0.0 });
        }
        if i % 6 == 0 {
            both.push(e);
        }
    }
    // Holes from despawns must not confuse it.
    w.despawn(both.remove(1));
    let mut seen = Vec::new();
    w.join_mut::<Velocity, Position>(|e, v, p| {
        p.x += v.x;
        seen.push(e);
    });
    seen.sort();
    assert_eq!(seen, both);
    assert_eq!(w.get::<Position>(both[1]).unwrap().x, 13.0);
    // No B storage at all: nothing happens.
    w.join_mut::<Position, noir_core::components::Name>(|_, _, _| panic!("no Name exists"));
}

#[test]
fn the_state_hash_covers_the_rng_and_tiles() {
    // CORE-7: two worlds that differ only in random draws or one tile hashed the same.
    let a = noir_core::World::new(1);
    let mut b = noir_core::World::new(1);
    b.rng.next_u32();
    assert_ne!(a.state_hash(), b.state_hash());

    let map = |rows: &str| {
        let mut w = noir_core::World::new(1);
        let e = w.spawn();
        w.insert(
            e,
            noir_core::tilemap::Tilemap {
                file: "m.txt".into(),
                tile: 16.0,
                legend: vec![('#', [255; 4])],
                solid: "#".into(),
                rows: rows.lines().map(|l| l.chars().collect()).collect(),
                ..Default::default()
            },
        );
        w.state_hash()
    };
    assert_ne!(map("#.\n.."), map("..\n.#"));
}

#[test]
#[should_panic(expected = "two component types are named `Position`")]
fn two_components_with_one_name_are_refused() {
    // CORE-2: the second silently replaced the first, and hashes depended on the order.
    noir_core::scene_component! {
        struct Position { x: f32 = 0.0 }
    }
    noir_core::scene::Registry::new().register::<Position>();
}

#[test]
fn the_prelude_has_angle() {
    // NEW-1: games that rotate things had to import Angle on their own.
    use noir_core::prelude::*;
    assert_eq!(Angle(1.0).0, 1.0);
}
